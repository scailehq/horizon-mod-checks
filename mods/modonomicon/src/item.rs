//! The books as things to hold, `ModonomiconItem`.
use crate::client::Client;
use crate::i18n;
use crate::ids;
use crate::items::component;
use crate::log;
use crate::model::Book;
use crate::order;
use crate::server::{Server, pay};
use crate::shelf::Shelf;
use mod_api::{
    ClientHost, Component, Host, HostSide, Identifier, InteractionResult, ItemNameEvent, ItemPart, ItemStack, Tag, Text, TooltipComponentDrawEvent,
    TooltipEvent, UseItemEvent,
};
use std::sync::Arc;

pub const BOOK: &str = "modonomicon:modonomicon";

pub struct Name(&'static str);
pub struct Switch(&'static str);

pub const BOOK_ID: Name = Name("modonomicon:book_id");
pub const BOOK_OPEN: Switch = Switch("modonomicon:book_open");
pub const COMPONENTS: [&str; 2] = [BOOK_ID.0, BOOK_OPEN.0];

impl Component for Name {
    type Value = String;

    fn id(&self) -> &str {
        self.0
    }

    fn decode(&self, value: &Tag) -> Option<String> {
        match value {
            Tag::String(id) => crate::ids::parse(&id.to_string_lossy()).ok(),
            _ => None,
        }
    }

    fn encode(&self, value: String) -> Tag {
        Tag::String(value.as_str().into())
    }
}

impl Component for Switch {
    type Value = bool;

    fn id(&self) -> &str {
        self.0
    }

    fn decode(&self, value: &Tag) -> Option<bool> {
        match value {
            Tag::Byte(value) => Some(*value != 0),
            _ => None,
        }
    }

    fn encode(&self, value: bool) -> Tag {
        Tag::Byte(value.into())
    }
}

/// The other items, that only show how a book can look.
const LOOKS: [&str; 5] = ["modonomicon_blue", "modonomicon_green", "modonomicon_purple", "modonomicon_red", "leaflet"];
const TAB: &str = "modonomicon:modonomicon";

/// The books that a tab of the creative inventory gets.
pub fn in_tab(host: &dyn Host, shelf: &Shelf, tab: &str) -> Vec<ItemStack> {
    let Some(key) = Identifier::parse(BOOK).ok().and_then(|id| host.item_key(&id)) else { return Vec::new() };
    let wanted = shelf.books.iter().filter(|book| {
        book.make_item && (tab == TAB || ids::parse(&book.creative_tab).is_ok_and(|id| id == tab))
    });
    let stack = |book: &Arc<Book>| {
        let mut stack = ItemStack::of(key);
        stack.set(&BOOK_ID, book.id.clone()).ok()?;
        Some(stack)
    };
    wanted.filter_map(stack).collect()
}

pub fn is_ours(host: &dyn Host, stack: &ItemStack) -> bool {
    plain(host).any(|own| own.same_item(stack))
}

/// Every item of ours without anything on it.
pub fn plain(host: &dyn Host) -> impl Iterator<Item = ItemStack> {
    let all = LOOKS.map(ids::own).into_iter().chain([BOOK.to_owned()]);
    all.filter_map(|id| Some(ItemStack::of(host.item_key(&Identifier::parse(&id).ok()?)?)))
}

/// Every component that the game itself has.
const GAME: &str = "\
custom_data max_stack_size max_damage damage unbreakable use_effects custom_name minimum_attack_charge damage_type \
item_name item_model lore rarity enchantments can_place_on can_break attribute_modifiers custom_model_data \
tooltip_display repair_cost creative_slot_lock enchantment_glint_override intangible_projectile food consumable \
use_remainder use_cooldown damage_resistant tool weapon attack_range enchantable equippable repairable glider \
tooltip_style death_protection blocks_attacks piercing_weapon kinetic_weapon attack_animation interact_animation \
additional_trade_cost block_transformer villager_food dispense_behavior stored_enchantments dye dyed_color map_id \
map_decorations map_post_processing charged_projectiles bundle_contents potion_contents potion_duration_scale \
suspicious_stew_effects writable_book_content written_book_content trim debug_stick_state entity_data \
bucket_entity_data block_entity_data instrument provides_trim_material ominous_bottle_amplifier jukebox_playable \
provides_banner_patterns recipes lodestone_tracker firework_explosion fireworks profile note_block_sound \
banner_patterns base_color pot_decorations container block_state bees sulfur_cube_content lock container_loot \
break_sound compostable cooking_fuel brewing_fuel mob_visibility villager/variant wolf/variant wolf/sound_variant \
wolf/collar fox/variant salmon/size parrot/variant tropical_fish/pattern tropical_fish/base_color \
tropical_fish/pattern_color mooshroom/variant rabbit/variant pig/variant pig/sound_variant cow/variant \
cow/sound_variant chicken/variant chicken/sound_variant zombie_nautilus/variant frog/variant horse/variant \
painting/variant llama/variant axolotl/variant cat/variant cat/sound_variant cat/collar sheep/color shulker/color \
provides_pottery_pattern sign_text_front sign_text_back waxed cushion/color";

pub struct Part {
    pub server: Arc<Server>,
    pub client: Arc<Client>,
}

impl Part {
    fn book(&self, stack: &ItemStack, id: Option<&str>) -> Option<Arc<Book>> {
        let id = stack.get(&BOOK_ID).or_else(|| id.map(str::to_owned))?;
        // A server without a player of its own has the books too.
        self.client.shelf().book(&id).cloned().or_else(|| self.server.book_if_made(&id))
    }

    /// `use`. `id` is the book of an item that is always the same one.
    pub fn open(&self, host: HostSide<'_>, event: &UseItemEvent<'_>, id: Option<&str>) -> InteractionResult {
        match host {
            HostSide::Server(host) => {
                let mut stack = event.stack.clone();
                if stack.set(&BOOK_OPEN, true).is_ok()
                    && let Some(player) = host.player(event.player)
                {
                    pay::hold(host, player, event.hand, Some(stack));
                }
            }
            HostSide::Client(_) => match self.book(event.stack, id) {
                Some(book) => self.client.open(&book.id),
                None => log::error("ModonomiconItem: ItemStack has no tag!"),
            },
        }
        InteractionResult::Success
    }

    pub fn name(&self, event: &mut ItemNameEvent<'_>, id: Option<&str>) {
        if let Some(book) = self.book(event.stack, id) {
            *event.name = Some(Text::translate(book.name.clone(), Vec::new()));
        }
    }

    /// `appendHoverText`.
    pub fn tell(&self, host: &dyn ClientHost, event: &mut TooltipEvent<'_>, id: Option<&str>) {
        let mut say = |line: Text| event.lines.push((line, u32::MAX));
        let Some(book) = self.book(event.stack, id) else {
            return say(colored(Text::translate(i18n::ITEM_NO_BOOK_FOUND_FOR_STACK, vec![everything(host, event.stack)]), "dark_gray"));
        };
        if host.gui_options().advanced_item_tooltips {
            say(colored(Text::literal("Book ID: "), "dark_gray").append(colored(Text::literal(book.id.clone()), "red")));
        }
        if !book.tooltip.trim().is_empty() {
            say(colored(Text::translate(book.tooltip.clone(), Vec::new()), "gray"));
        }
    }
}

#[mod_api::horizon_part]
impl ItemPart for Part {
    fn use_item(&self, host: HostSide<'_>, event: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        Some(self.open(host, event, None))
    }

    fn item_name(&self, _: &dyn Host, event: &mut ItemNameEvent<'_>) {
        self.name(event, None);
    }

    fn tooltip(&self, host: &dyn ClientHost, event: &mut TooltipEvent<'_>) {
        self.tell(host, event, None);
    }

    /// The only picture in a tooltip of ours: the hint under the name of an item that a book tells about.
    fn tooltip_component_draw(&self, host: &dyn ClientHost, event: &mut TooltipComponentDrawEvent<'_>) {
        self.client.draw_hint(host, event);
    }
}

fn colored(mut text: Text, color: &str) -> Text {
    text.style.color = Some(color.to_owned());
    text
}

/// Every component of a thing, its kind's too, as `NbtUtils.toPrettyComponent` writes them.
fn everything(host: &dyn Host, stack: &ItemStack) -> Text {
    let defaults = |item, id: &str| host.item_default_component(item, id);
    let ids = GAME.split_whitespace().map(|id| format!("minecraft:{id}")).chain(COMPONENTS.map(str::to_owned));
    pretty_all(ids.filter_map(|id| component(stack, &id, &defaults).map(|value| (id, value))).collect())
}

fn listed(open: &str, parts: impl Iterator<Item = Text>, close: &str) -> Text {
    let mut all = Text::literal(open);
    for (number, part) in parts.enumerate() {
        if number > 0 {
            all = all.append(Text::literal(", "));
        }
        all = all.append(part);
    }
    all.append(Text::literal(close))
}

fn pretty_all(all: Vec<(String, Tag)>) -> Text {
    let parts = order::hash_map_by(all, order::text_hash).into_iter().map(|(name, value)| {
        let simple = |letter: char| letter.is_ascii_alphanumeric() || "._+-".contains(letter);
        let name = if name.chars().all(simple) && !name.is_empty() { colored(Text::literal(name), "aqua") } else { quoted(&name, "aqua") };
        name.append(Text::literal(": ")).append(pretty(&value))
    });
    listed("{", parts, "}")
}

/// `StringTag.quoteAndEscape`, with only what is inside in a colour.
fn quoted(text: &str, color: &str) -> Text {
    let quote = if text.contains('"') && !text.contains('\'') { "'" } else { "\"" };
    let inside: String = text.chars().flat_map(|letter| match letter {
        '\\' => vec!['\\', '\\'],
        '"' if quote == "\"" => vec!['\\', '"'],
        '\n' => vec!['\\', 'n'],
        letter => vec![letter],
    }).collect();
    Text::literal(quote).append(colored(Text::literal(inside), color)).append(Text::literal(quote))
}

/// `TextComponentTagVisitor`.
fn pretty(tag: &Tag) -> Text {
    let number = |number: String, kind: &str| {
        let number = colored(Text::literal(number), "gold");
        if kind.is_empty() { number } else { number.append(colored(Text::literal(kind), "red")) }
    };
    let array = |kind: &str, all: Vec<String>| {
        let open = Text::literal("[").append(colored(Text::literal(kind), "red")).append(Text::literal(";"));
        let mut text = open;
        for (at, one) in all.into_iter().enumerate() {
            text = text.append(Text::literal(if at == 0 { " " } else { ", " })).append(colored(Text::literal(one), "gold"));
        }
        text.append(Text::literal("]"))
    };
    match tag {
        Tag::End => Text::literal(""),
        Tag::Byte(value) => number(value.to_string(), "b"),
        Tag::Short(value) => number(value.to_string(), "s"),
        Tag::Int(value) => number(value.to_string(), ""),
        Tag::Long(value) => number(value.to_string(), "L"),
        Tag::Float(value) => number(format!("{:?}", f32::from_bits(*value)), "f"),
        Tag::Double(value) => number(format!("{:?}", f64::from_bits(*value)), "d"),
        Tag::String(text) => quoted(&text.to_string_lossy(), "green"),
        Tag::List(all) => listed("[", all.iter().map(pretty), "]"),
        Tag::Compound(all) => pretty_all(all.iter().map(|(name, value)| (name.to_string_lossy(), value.clone())).collect()),
        Tag::ByteArray(all) => array("B", all.iter().map(|one| (*one as i8).to_string()).collect()),
        Tag::IntArray(all) => array("I", all.iter().map(i32::to_string).collect()),
        Tag::LongArray(all) => array("L", all.iter().map(i64::to_string).collect()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn components_are_written_as_the_game_does() {
        let tag = Tag::Compound([
            ("blockState".into(), Tag::List(vec![Tag::Int(1), Tag::Float(1.5f32.to_bits())])),
            ("x".into(), Tag::Byte(1)),
            ("a:b".into(), Tag::String("say \"hi\"".into())),
            ("y".into(), Tag::IntArray(vec![1, 2])),
        ].into_iter().collect());
        let Tag::Compound(all) = &tag else { unreachable!() };
        assert_eq!(all.len(), 4);
        let text = pretty(&tag).plain();
        assert!(text.contains("blockState: [1, 1.5f]") && text.contains("x: 1b"), "{text}");
        assert!(text.contains("\"a:b\": 'say \"hi\"'") && text.contains("y: [I; 1, 2]"), "{text}");
    }
}
