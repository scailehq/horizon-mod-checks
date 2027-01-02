//! `/curios`: `CuriosCommand` and `CurioArgumentType`.
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use mod_api::{
    AttributeModifier, AttributeOperation, CommandArgumentError, CommandArgumentKind, CommandArgumentType, CommandArgumentValue,
    CommandInvocation, CommandSender, CommandSuggestion, Host, Identifier, ItemRarity, ItemResource, ItemStack, PlayerRef,
    ServerHost, Text, TextHover, Holder,
    text::{TextClick, TextStyle},
};

use crate::server::{self, Wearer};
use crate::slots::{Side, Slots, on};
use crate::{api, events, net, view};

pub const USAGES: [&str; 8] = [
    "curios list",
    "curios replace <slot:curios:slot> <index:integer> <player:player> with <item:item> [count:integer]",
    "curios set <slot:curios:slot> <player:player> [amount:integer]",
    "curios add <slot:curios:slot> <player:player> [amount:integer]",
    "curios remove <slot:curios:slot> <player:player> [amount:integer]",
    "curios clear <player:player> [slot:curios:slot]",
    "curios drop <player:player> [slot:curios:slot]",
    "curios reset <player:player>",
];

/// The name of a kind of slot.
pub struct SlotArgument;

impl CommandArgumentType for SlotArgument {
    fn kind(&self) -> CommandArgumentKind {
        CommandArgumentKind::Word
    }

    /// Any word: [`run`] refuses a slot that isn't there. Refused here, Horizon adds a second line to the message, and a
    /// function of a data pack is read before there are any slots.
    fn parse(&self, text: &str) -> Result<String, CommandArgumentError> {
        Ok(text.into())
    }

    fn suggest(&self, _: Option<&CommandSender>, typed: &str) -> Vec<CommandSuggestion> {
        let typed = typed.to_lowercase();
        let slots = on(Side::Server);
        // `SharedSuggestionProvider.suggest`, and the chat sorts what it shows.
        slots.types.keys().filter(|id| begins(&id.to_lowercase(), &typed)).map(CommandSuggestion::new).collect()
    }
}

/// `SharedSuggestionProvider.matchesSubStr`: from the start, or after a `.` or `_`.
fn begins(id: &str, typed: &str) -> bool {
    id.starts_with(typed) || id.match_indices(['.', '_']).any(|(place, _)| id[place + 1..].starts_with(typed))
}

/// What Java's `HashMap` goes by: `size` things put in one after the other, in the order it gives them back.
fn hash_order<T>(things: &mut [T], name: impl Fn(&T) -> &str) {
    let mut table = 16;
    while things.len() * 4 > table * 3 {
        table *= 2;
    }
    things.sort_by_cached_key(|thing| {
        let hash = name(thing).encode_utf16().fold(0u32, |hash, unit| hash.wrapping_mul(31).wrapping_add(unit.into()));
        (hash ^ hash >> 16) as usize & (table - 1)
    });
}

/// Each kind of slot and the mods it comes from, as `list` tells them.
fn lines(slots: &Slots) -> Vec<String> {
    let mut all: Vec<_> = slots.mods.iter().collect();
    hash_order(&mut all, |(id, _)| id);
    let line = |(id, mods): (&String, &std::collections::BTreeSet<String>)| {
        let mut mods: Vec<&str> = mods.iter().map(String::as_str).collect();
        hash_order(&mut mods, |name| name);
        format!("{id} - {}", mods.join(", "))
    };
    all.into_iter().map(line).collect()
}

/// The names as the game shows them, with the colour and the marks of a team. The game hands them over just before a command
/// of ours runs (`src/mixins/names.rs`), because a mod can't ask for them. A region only knows its own players, so it leaves the
/// others as they are.
static SHOWN: LazyLock<Mutex<HashMap<u128, Text>>> = LazyLock::new(Default::default);

pub fn shown(names: Vec<(u128, Text)>) {
    SHOWN.lock().unwrap_or_else(|broken| broken.into_inner()).extend(names);
}

/// `Player.getDisplayName`.
fn name_of(host: &dyn Host, player: PlayerRef) -> Text {
    let known = SHOWN.lock().unwrap_or_else(|broken| broken.into_inner()).get(&player.uuid()).cloned();
    if let Some(name) = known {
        return name;
    }
    let name = player.name(host).unwrap_or_default();
    let uuid = player.uuid();
    let mut style = TextStyle::default();
    style.click = Some(TextClick::SuggestCommand(format!("/tell {name} ")));
    style.hover = Some(TextHover::Entity {
        kind: "minecraft:player".into(),
        id: [(uuid >> 64) as u64, uuid as u64],
        name: Some(Box::new(Text::literal(&name))),
    });
    style.insertion = Some(name.clone());
    Text::literal(name).with_style(style)
}

/// `ItemStack.getDisplayName`.
fn name_of_stack(host: &dyn Host, stack: Option<&ItemStack>) -> Text {
    let brackets = |name| Text::translate("chat.square_brackets", vec![name]);
    let Some(stack) = stack else {
        let mut style = TextStyle::default();
        style.color = Some("white".into());
        return brackets(Text::translate("block.minecraft.air", Vec::new())).with_style(style);
    };
    let item = ItemResource::of(stack);
    let mut name = host.hover_name_text(stack).unwrap_or_default();
    if stack.components().is_some_and(|own| own.as_nbt().contains_key(&"minecraft:custom_name".into())) {
        let mut style = TextStyle::default();
        style.italic = Some(true);
        name = Text::literal("").append(name).with_style(style);
    }
    let mut style = TextStyle::default();
    let color = match item.rarity(host) {
        ItemRarity::Uncommon => "yellow",
        ItemRarity::Rare => "aqua",
        ItemRarity::Epic => "light_purple",
        _ => "white",
    };
    style.color = Some(color.into());
    style.hover = Some(TextHover::Item {
        id: stack.item().id(host),
        count: stack.count(),
        components: stack.components().map(|own| mod_api::Tag::Compound(own.as_nbt().clone())),
    });
    brackets(name).with_style(style)
}

fn tell(host: &mut dyn ServerHost, key: &str, arguments: Vec<Text>) {
    let _ = host.commands().feedback_broadcast(Text::translate(format!("commands.curios.{key}.success"), arguments));
}

fn fail(host: &mut dyn ServerHost, text: Text) {
    let _ = host.mod_command_fail(text);
}

/// What the command of a player does to the number of slots.
fn modifier(amount: f64) -> AttributeModifier {
    AttributeModifier::new(Identifier::parse("curios:command").expect("a right name"), amount, AttributeOperation::AddValue)
}

/// What a command or a reload does to somebody's slots, apart from what it answers.
pub enum Deed {
    /// Also with a number that no slot has: then nothing happens, as in the original.
    Put { id: String, index: usize, stack: Option<ItemStack> },
    Set { id: String, wanted: i32 },
    /// `accumulateSlotModifier`.
    More { id: String, amount: i32 },
    /// From one kind of slot, or from all.
    Empty { id: Option<String>, falls: bool },
    Reset,
    /// The files were read again, or the player comes: not a command.
    Fit,
}

/// Does it now, or in the player's own next tick when another region holds them: only that one can change what they wear.
pub fn give(host: &mut dyn ServerHost, player: PlayerRef, deed: Deed) {
    match Wearer::player(host, player) {
        Some(wearer) => deed.done(host, &wearer),
        None => server::soon(player.uuid(), deed),
    }
}

impl Deed {
    pub fn done(self, host: &mut dyn ServerHost, wearer: &Wearer) {
        match self {
            Self::Put { id, index, stack } => {
                api::put(host, wearer.entity, &id, index, stack);
            }
            Self::Set { id, wanted } => {
                api::modify(host, wearer.entity, &id, |handler| {
                    let command = modifier(0.0).id;
                    let before = handler.modifiers().iter().find(|known| known.id == command).map(|known| known.amount);
                    let differs = f64::from(wanted.wrapping_sub(handler.size() as i32)) + before.unwrap_or(0.0);
                    handler.remove_modifier(&command);
                    handler.add_permanent(modifier(differs));
                });
            }
            Self::More { id, amount } => {
                api::modify(host, wearer.entity, &id, |handler| {
                    let command = modifier(0.0).id;
                    let before = handler.modifiers().iter().find(|known| known.id == command).map(|known| known.amount);
                    handler.remove_modifier(&command);
                    handler.add_permanent(modifier(f64::from(amount) + before.unwrap_or(0.0)));
                });
            }
            Self::Empty { id, falls } => {
                let taken = empty(host, wearer, id.as_deref());
                if falls && let Some(player) = wearer.player {
                    taken.into_iter().for_each(|stack| drop(host, player, stack));
                }
            }
            Self::Reset => server::reset(host, wearer),
            Self::Fit => {
                if server::arrives(host, wearer) {
                    server::configure(host, wearer);
                }
                net::send_worn_to_all(host, wearer.entity, wearer.player, &server::everything(wearer));
                if let Some(player) = wearer.player {
                    view::slots_changed(host, player);
                }
            }
        }
    }
}

/// Takes everything out of some slots, and gives it back when it has to fall: in the order of the slots, each with what is
/// worn before what only shows.
fn empty(host: &mut dyn ServerHost, wearer: &Wearer, id: Option<&str>) -> Vec<ItemStack> {
    server::change(host, wearer, |worn| {
        let mut taken = Vec::new();
        for handler in worn.handlers.iter_mut().filter(|handler| id.is_none_or(|id| handler.id == id)) {
            for (stack, cosmetic) in handler.stacks.now.iter_mut().zip(&mut handler.cosmetics.now) {
                taken.extend([stack.take(), cosmetic.take()].into_iter().flatten());
            }
        }
        taken
    })
}

/// `ServerPlayer.drop(stack, true, false)`: in any direction.
fn drop(host: &mut dyn ServerHost, player: PlayerRef, stack: ItemStack) {
    let entity = player.entity();
    if let (Some(level), Some(drop)) = (entity.level(host), events::falls(host, entity, stack)) {
        let [x, y, z] = drop.position;
        let _ = level.spawn_item_with_motion(host, x, y, z, drop.stack, drop.velocity, 40);
    }
}

/// True when the command was ours.
pub fn run(host: &mut dyn ServerHost, command: &CommandInvocation) -> bool {
    let words: Vec<&str> = command.literals.iter().map(String::as_str).collect();
    let ["curios", what, ..] = words[..] else { return false };
    let number = |name: &str| match command.argument(name) {
        Some(CommandArgumentValue::Integer(number)) => Some(*number),
        _ => None,
    };
    let slot = match command.argument("slot") {
        Some(CommandArgumentValue::Custom { value, .. }) => Some(value.as_str()),
        _ => None,
    };
    if let Some(slot) = slot.filter(|slot| on(Side::Server).get(slot).is_none()) {
        fail(host, Text::translate("argument.curios.type.unknown", vec![Text::literal(slot)]));
        return true;
    }
    if what == "list" {
        for line in lines(&on(Side::Server)) {
            let _ = host.commands().feedback(Text::literal(line));
        }
        return true;
    }
    let Some(CommandArgumentValue::Player(player)) = command.argument("player") else { return false };
    let player = *player;
    // What they wear is known everywhere, also when another region holds them.
    let has = |id: &str| server::worn_by(Holder::Player(player.uuid())).is_some_and(|worn| worn.get(id).is_some());
    let name = name_of(host, player);
    let id = slot.unwrap_or_default();
    let text = |id: &str| Text::literal(id);
    match what {
        "replace" => {
            let (Some(index), Some(CommandArgumentValue::Item(item))) = (number("index"), command.argument("item")) else { return false };
            let count = number("count").unwrap_or(1);
            let most = events::most_on_a_stack(host, item);
            if count > most as i32 {
                let named = Text::literal(item.item().id(host));
                fail(host, Text::translate("arguments.item.overstacked", vec![named, Text::literal(most.to_string())]));
                return true;
            }
            let stack = u32::try_from(count).ok().filter(|count| *count > 0).map(|count| {
                let mut stack = item.clone();
                let _ = stack.set_count(count);
                stack
            });
            let told = name_of_stack(host, stack.as_ref());
            if index < 0 && has(id) {
                // The original asks for a slot that can't be, and breaks. This is what Minecraft says itself (PORT.md, B69).
                fail(host, Text::translate("argument.integer.low", vec![Text::literal("0"), Text::literal(index.to_string())]));
                return true;
            }
            if let Ok(index) = usize::try_from(index) {
                give(host, player, Deed::Put { id: id.into(), index, stack });
            }
            tell(host, "replace", vec![text(id), name, told]);
        }
        "set" => {
            let wanted = number("amount").unwrap_or(1);
            if has(id) {
                give(host, player, Deed::Set { id: id.into(), wanted });
                tell(host, "set", vec![text(id), text(&wanted.to_string()), name]);
            }
        }
        "add" | "remove" => {
            let amount = number("amount").unwrap_or(1);
            if has(id) {
                let more = if what == "add" { amount } else { amount.wrapping_neg() };
                give(host, player, Deed::More { id: id.into(), amount: more });
                tell(host, what, vec![text(&amount.to_string()), text(id), name]);
            }
        }
        "clear" | "drop" => {
            if slot.is_some_and(|id| !has(id)) {
                return true;
            }
            give(host, player, Deed::Empty { id: slot.map(Into::into), falls: what == "drop" });
            match slot {
                Some(id) => tell(host, what, vec![text(id), name]),
                None => tell(host, &format!("{what}All"), vec![name]),
            }
        }
        "reset" => {
            give(host, player, Deed::Reset);
            tell(host, "reset", vec![name]);
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the real one answered to `/curios list` on a server.
    #[test]
    fn the_list_has_javas_order() {
        let mut slots = Slots::default();
        for id in ["back", "belt", "body", "bracelet", "charm", "curio", "entities/e", "feet", "hands", "head", "necklace", "ring"] {
            let mods = slots.mods.entry(id.into()).or_default();
            if id != "entities/e" {
                mods.insert("curios".into());
            }
            if ["charm", "entities/e", "ring"].contains(&id) {
                mods.insert("t".into());
            }
        }
        let expected = "head - curios|feet - curios|hands - curios|charm - t, curios|belt - curios|ring - t, curios|entities/e - t|\
            back - curios|bracelet - curios|necklace - curios|body - curios|curio - curios";
        assert_eq!(lines(&slots).join("|"), expected);
    }

    #[test]
    fn a_word_may_begin_after_a_line() {
        assert!(begins("ring", "ri") && begins("left_ring", "ri") && !begins("ring", "in"));
    }
}
