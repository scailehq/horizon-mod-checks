//! The wand (`LuminaxWandItem`): what it keeps, its lines under the pointer, and painting a block with it.
use crate::colour;
use mod_api::{
    ClientHost, BlockMetadata, Component, Compound, Hand, HostBlockStates, HostSide, HostTransaction, InteractionResult, ItemKey, ItemPart, ItemPlace, ItemStack,
    BlockUpdateFlags, NeighbourUpdate, PlayerRef, ServerHost, Tag, Text, TooltipEvent, UseOnEvent, LevelRef,
};
use mod_api::text::TextStyle;
use std::sync::OnceLock;

/// The wand's item.
pub const WAND: &str = "luminax:luminax_wand";
/// The colour of a new wand and of a block that never got one.
pub const WHITE: i32 = 0xFF_FFFF;

/// `luminax:color`.
pub struct Colour;
/// `luminax:glowing`.
pub struct Glowing;

/// A whole number as Java reads it from any kind of number.
pub fn whole(tag: &Tag) -> Option<i32> {
    match tag {
        Tag::Byte(v) => Some(i32::from(*v)),
        Tag::Short(v) => Some(i32::from(*v)),
        Tag::Int(v) => Some(*v),
        Tag::Long(v) => Some(*v as i32),
        // Java's `NumericTag.intValue` rounds these down.
        Tag::Float(v) => Some(f32::from_bits(*v).floor() as i32),
        Tag::Double(v) => Some(f64::from_bits(*v).floor() as i32),
        _ => None,
    }
}

impl Component for Colour {
    type Value = i32;
    fn id(&self) -> &str {
        "luminax:color"
    }
    fn decode(&self, value: &Tag) -> Option<i32> {
        whole(value)
    }
    fn encode(&self, value: i32) -> Tag {
        Tag::Int(value)
    }
}

impl Component for Glowing {
    type Value = bool;
    fn id(&self) -> &str {
        "luminax:glowing"
    }
    fn decode(&self, value: &Tag) -> Option<bool> {
        whole(value).map(|value| value != 0)
    }
    fn encode(&self, value: bool) -> Tag {
        Tag::Byte(i8::from(value))
    }
}

/// What `stack` has for `component`: its own value, else the `usual` one of every wand. `None` when a command took it away.
fn value<C: Component>(stack: &ItemStack, component: &C, usual: C::Value) -> Option<C::Value> {
    let gone = format!("!{}", component.id());
    let taken = stack.components().is_some_and(|parts| parts.as_nbt().get(&gone.as_str().into()).is_some());
    if taken { None } else { Some(stack.get(component).unwrap_or(usual)) }
}

pub fn colour_of(stack: &ItemStack) -> Option<i32> {
    value(stack, &Colour, WHITE)
}

pub fn glow_of(stack: &ItemStack) -> Option<bool> {
    value(stack, &Glowing, false)
}

/// Gives `stack` a value; the usual one isn't kept on the item, as in Java.
fn put<C: Component>(stack: &mut ItemStack, component: &C, new: C::Value, usual: bool) {
    if usual {
        stack.remove(component);
    } else {
        let _ = stack.set(component, new);
    }
}

pub fn set_colour(stack: &mut ItemStack, colour: i32) {
    put(stack, &Colour, colour, colour == WHITE);
}

pub fn set_glow(stack: &mut ItemStack, glows: bool) {
    put(stack, &Glowing, glows, !glows);
}

/// The wand's key, for where no host can be asked.
static KEY: OnceLock<ItemKey> = OnceLock::new();

pub fn know(key: ItemKey) {
    let _ = KEY.set(key);
}

pub fn is_wand(stack: &ItemStack) -> bool {
    KEY.get().is_some_and(|key| stack.item() == *key)
}

/// `LuminaxWandItem.find`: the wand in the main hand, else the one in the off hand.
pub fn find(mut held: impl FnMut(Hand) -> Option<ItemStack>) -> Option<(Hand, ItemStack)> {
    [Hand::Main, Hand::Off].into_iter().find_map(|hand| held(hand).filter(is_wand).map(|stack| (hand, stack)))
}

/// The same for a player on the server.
pub fn held_by(host: &mut dyn ServerHost, player: u128) -> Option<(ItemPlace, ItemStack)> {
    let place = |hand| ItemPlace::PlayerHand { player, hand };
    find(|hand| place(hand).stack(host)).map(|(hand, stack)| (place(hand), stack))
}

/// Changes the wand `player` holds, where it is. Says whether there is one.
pub fn change(host: &mut dyn ServerHost, player: u128, change: impl Fn(&mut ItemStack)) -> bool {
    let Some((place, _)) = held_by(host, player) else {
        return false;
    };
    host.transaction(|host, tx| if place.edit(host, tx, |stack| change(stack)) { Ok(()) } else { Err(()) }).is_ok()
}

/// A line's text in one colour.
pub fn coloured(text: Text, colour: &str) -> Text {
    let mut style = TextStyle::default();
    style.color = Some(colour.into());
    text.with_style(style)
}

/// "Enabled" in green or "Disabled" in red.
pub fn on_or_off(on: bool) -> Text {
    if on {
        coloured(Text::translate("generic.sathlib.enabled", vec![]), "dark_green")
    } else {
        coloured(Text::translate("generic.sathlib.disabled", vec![]), "dark_red")
    }
}

/// `appendHoverText`: "Color: #RRGGBB" in its own colour, and "Glowing: Enabled" or "Disabled".
pub fn lines(stack: &ItemStack) -> [Text; 2] {
    let line = |name: &str, value: Text| {
        Text::literal("")
            .append(coloured(Text::translate(name, vec![]), "gray"))
            .append(coloured(Text::literal(": "), "gray"))
            .append(value)
    };
    let hex = colour::hex(colour_of(stack).unwrap_or(WHITE) as u32);
    [
        line("property.luminax.color", coloured(Text::literal(hex.clone()), &hex)),
        line("property.luminax.glowing", on_or_off(glow_of(stack).unwrap_or(false))),
    ]
}

pub struct Wand;

#[mod_api::horizon_part]
impl ItemPart for Wand {
    fn tooltip(&self, _: &dyn ClientHost, event: &mut TooltipEvent<'_>) {
        event.lines.extend(lines(event.stack).map(|line| (line, 0xFFFF_FFFF)));
    }

    fn use_on(&self, host: HostSide, event: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Server(host) = host else {
            return Some(InteractionResult::Consume);
        };
        let level = host.player(event.player).and_then(|player: PlayerRef| player.level(host));
        let painted = level.is_some_and(|level| paint(host, level, event.pos, event.stack));
        Some(if painted { InteractionResult::SuccessServer } else { InteractionResult::Fail })
    }
}

/// `updateBlock`: the block at `pos` gets the wand's colour and glow. False when it isn't one of Luminax's blocks.
fn paint(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], wand: &ItemStack) -> bool {
    let Some(state) = level.block_state(host, pos) else {
        return false;
    };
    let ours = host
        .block_states()
        .name(state.block())
        .is_ok_and(crate::blocks::is_luminax);
    if !ours || host.block_entity(level, pos).is_none() {
        return false;
    }
    crate::blocks::set_colour(host, level, pos, colour_of(wand).unwrap_or(WHITE));
    let glows = if glow_of(wand).unwrap_or(false) { "true" } else { "false" };
    let states = host.block_states();
    if let Ok(new) = state.with(&states, "lit", glows)
        && new != state
    {
        let _ = level.set_block(host, pos, new, BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS);
    }
    true
}

/// The saved form of a block's colour.
pub fn saved(colour: i32) -> Compound {
    let mut data = Compound::new();
    data.insert("color".into(), Tag::Int(colour));
    data
}

/// The colour in a block's saved form (`loadAdditional`).
pub fn read(data: &Compound) -> i32 {
    data.get(&"color".into()).and_then(whole).unwrap_or(WHITE)
}

/// `Level.updateNeighborsAt`.
pub fn tell_neighbours(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) {
    if let Some(state) = level.block_state(host, pos) {
        let _ = level.update_neighbors(host, pos, state, NeighbourUpdate::Neighbours);
    }
}
