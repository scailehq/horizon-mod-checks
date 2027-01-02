//! What an item says about where it can be worn, and what it gives there: `CuriosClientEvents`, and NeoForge's
//! `IAttributeExtension` for how a bonus reads.
use mod_api::__private::AttributeDeclaration;
use mod_api::{AttributeDisplay, AttributeModifier, AttributeOperation, ClientHost, ItemStack, Sentiment, Text, text::TextStyle};

use crate::attributes::{self, Gives};
use crate::curio;
use crate::rules::{self, Slot, in_tag};
use crate::slots::{CURIO, Side, on};

type Line = (Text, u32);

/// The text keeps its own colours.
const OWN_COLOURS: u32 = u32::MAX;

fn coloured(text: Text, colour: &str) -> Text {
    let mut style = TextStyle::default();
    style.color = Some(colour.into());
    text.with_style(style)
}

/// `getItemStackSlots`: the kinds to name. A slot that takes everything isn't told.
fn kinds(host: &dyn ClientHost, stack: &ItemStack, player: Option<u128>) -> Vec<String> {
    let slots = on(Side::Client);
    let player = player.and_then(|player| host.player(player)).map(|player| (player.entity(), "minecraft:player"));
    let found = rules::kinds_for(host, &slots, stack, player);
    let named = found.iter().filter(|kind| !kind.validators.contains("curios:all"));
    let mut ids: Vec<String> = named.map(|kind| kind.id.clone()).collect();
    if ids.iter().any(|id| id == CURIO) {
        if in_tag(host, stack, "curios:curio") {
            return vec![CURIO.into()];
        }
        ids.retain(|id| id != CURIO);
    }
    ids
}

/// The name of a slot without a text of its own: `left_RING` is `Left_ring`.
fn plain_name(id: &str) -> String {
    let mut letters = id.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters.as_str().to_lowercase().chars()).collect()).unwrap_or_default()
}

/// Right below the item's name.
pub fn slots(host: &dyn ClientHost, player: u128, stack: &ItemStack, lines: &mut Vec<Line>) {
    let ids = kinds(host, stack, Some(player));
    if ids.is_empty() {
        return;
    }
    let mut line = coloured(Text::translate("curios.tooltip.slot", Vec::new()).append(Text::literal(" ")), "gold");
    for (place, id) in ids.iter().enumerate() {
        let mut name = Text::translate_with_fallback(format!("curios.identifier.{id}"), plain_name(id), Vec::new());
        if place + 1 < ids.len() {
            name = name.append(Text::literal(", "));
        }
        line = line.append(coloured(name, "yellow"));
    }
    let mut own = vec![line];
    if let Some(curio) = curio::of(stack) {
        curio.slots_tooltip(&mut own, stack);
    }
    let place = 1.min(lines.len());
    lines.splice(place..place, own.into_iter().map(|line| (line, OWN_COLOURS)));
}

/// After what the item gives in the hand or as armour.
pub fn bonuses(host: &dyn ClientHost, player: Option<u128>, stack: &ItemStack, advanced: bool, lines: &mut Vec<Line>) {
    let mut own = Vec::new();
    let slots = on(Side::Client);
    let all = attributes::of(host, &slots, stack);
    if !all.list.is_empty() {
        for id in kinds(host, stack, player) {
            let given = grouped(all.in_slot(Slot { visible: true, ..Slot::kind(&id) }, &slots));
            if given.is_empty() {
                continue;
            }
            own.push(Text::literal(""));
            own.push(coloured(Text::translate(format!("curios.modifiers.{id}"), Vec::new()), "gold"));
            if player.is_some() {
                own.extend(given.iter().filter(|(_, modifier)| modifier.amount != 0.0).map(|(gives, modifier)| bonus(gives, modifier, advanced)));
            }
        }
    }
    if let Some(curio) = curio::of(stack) {
        curio.bonuses_tooltip(&mut own, stack);
    }
    lines.extend(own.into_iter().map(|line| (line, OWN_COLOURS)));
}

/// As Java's map keeps them: everything for the same thing together, and nothing twice.
fn grouped(given: Vec<(Gives, AttributeModifier)>) -> Vec<(Gives, AttributeModifier)> {
    let mut groups: Vec<(Gives, Vec<AttributeModifier>)> = Vec::new();
    for (gives, modifier) in given {
        match groups.iter_mut().find(|(known, _)| *known == gives) {
            Some((_, group)) if group.contains(&modifier) => {}
            Some((_, group)) => group.push(modifier),
            None => groups.push((gives, vec![modifier])),
        }
    }
    groups.into_iter().flat_map(|(gives, group)| group.into_iter().map(move |modifier| (gives.clone(), modifier))).collect()
}

/// `DecimalFormat("#.##")`.
fn number(value: f64) -> String {
    if value.is_infinite() {
        return if value > 0.0 { "\u{221e}" } else { "-\u{221e}" }.into();
    }
    let text = format!("{value:.2}");
    if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.').into() } else { text }
}

/// What a mod said of the attribute it adds.
type Declared<'a> = Option<&'a AttributeDeclaration>;

/// How much of an attribute is 100%, for the ones that NeoForge shows so.
fn percentage(attribute: &str, declared: Declared) -> Option<f64> {
    match attribute {
        "minecraft:knockback_resistance" => Some(100.0),
        "minecraft:movement_speed" => Some(1000.0),
        _ => (declared?.tooltip.display == AttributeDisplay::Percentage).then_some(100.0),
    }
}

/// `Attribute.getStyle`: good is blue and bad is red.
fn colour(attribute: Option<&str>, declared: Declared, more: bool) -> &'static str {
    let good = match attribute.and_then(|name| name.strip_prefix("minecraft:")) {
        Some("gravity" | "scale" | "waypoint_transmit_range" | "waypoint_receive_range") => return "gray",
        Some("burning_time" | "fall_damage_multiplier") => !more,
        _ => match declared.map_or(Sentiment::Positive, |declared| declared.sentiment) {
            Sentiment::Positive => more,
            Sentiment::Negative => !more,
            Sentiment::Neutral => return "gray",
        },
    };
    if good { "blue" } else { "red" }
}

/// `BooleanAttribute.toValueComponent`, in NeoForge's words.
fn switches(modifier: &AttributeModifier) -> &'static str {
    match modifier.operation {
        AttributeOperation::AddValue if modifier.amount > 0.0 => "Enables",
        AttributeOperation::AddMultipliedTotal if modifier.amount.trunc() == -1.0 => "Disables",
        _ => "Invalid",
    }
}

fn bonus(gives: &Gives, modifier: &AttributeModifier, advanced: bool) -> Text {
    let declared = if let Gives::Attribute(name) = gives { attributes::added(&name.to_string()) } else { None };
    told(gives, declared, modifier, advanced)
}

/// `toComponent`.
fn told(gives: &Gives, declared: Declared, modifier: &AttributeModifier, advanced: bool) -> Text {
    let amount = modifier.amount;
    let attribute = if let Gives::Attribute(name) = gives { Some(name.to_string()) } else { None };
    let value = match modifier.operation {
        AttributeOperation::AddValue => match attribute.as_deref().and_then(|name| percentage(name, declared)) {
            Some(scale) => format!("{}%", number(amount * scale)),
            None => number(amount),
        },
        _ => format!("{}%", number(amount * 100.0)),
    };
    let more = amount > 0.0;
    let line = match gives {
        Gives::Attribute(name) => {
            let sign = if more { "+" } else { "" };
            let name = if name.namespace() == "minecraft" { name.path().into() } else { format!("{}.{}", name.namespace(), name.path()) };
            let is_switch = declared.is_some_and(|declared| declared.tooltip.display == AttributeDisplay::Boolean);
            let start = if is_switch { format!("{} ", switches(modifier)) } else { format!("{sign}{value} ") };
            Text::literal(start).append(Text::translate(format!("attribute.name.{name}"), Vec::new()))
        }
        Gives::Slots(id) => {
            let key = format!("curios.modifiers.slots.{}{}", if more { "plus" } else { "take" }, if amount > 1.0 { ".multiple" } else { "" });
            Text::translate(key, vec![Text::literal(value), Text::translate(format!("curios.identifier.{id}"), Vec::new())])
        }
    };
    let line = coloured(line, colour(attribute.as_deref(), declared, more));
    if !advanced {
        return line;
    }
    let total = modifier.operation == AttributeOperation::AddMultipliedTotal;
    let exact = amount + f64::from(u8::from(total));
    let sign = if exact > 0.0 { "+" } else { "" };
    let exactly = match modifier.operation {
        AttributeOperation::AddValue => format!("[{sign}{}]", number(exact)),
        AttributeOperation::AddMultipliedBase => format!("[{sign}{}x]", number(exact)),
        _ => format!("[x{}]", number(exact)),
    };
    line.append(Text::literal(" ").append(coloured(Text::literal(exactly), "gray")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::Identifier;

    fn says(gives: Gives, amount: f64, operation: AttributeOperation, advanced: bool) -> (String, String) {
        let text = bonus(&gives, &AttributeModifier::new(Identifier::parse("a:b").unwrap(), amount, operation), advanced);
        (text.plain(), text.style.color.clone().unwrap())
    }

    #[test]
    fn a_bonus_reads_as_in_neoforge() {
        use AttributeOperation::{AddMultipliedBase, AddMultipliedTotal, AddValue};
        let of = |name: &str| Gives::Attribute(Identifier::parse(name).unwrap());
        let reads = |gives, amount, operation, text: &str, colour: &str| {
            assert_eq!(says(gives, amount, operation, true), (text.into(), colour.into()));
        };
        reads(of("minecraft:max_health"), 10.0, AddValue, "+10 attribute.name.max_health [+10]", "blue");
        reads(of("minecraft:max_health"), -1.5, AddValue, "-1.5 attribute.name.max_health [-1.5]", "red");
        reads(of("minecraft:movement_speed"), 0.01, AddValue, "+10% attribute.name.movement_speed [+0.01]", "blue");
        reads(of("minecraft:movement_speed"), 0.1, AddMultipliedTotal, "+10% attribute.name.movement_speed [x1.1]", "blue");
        reads(of("minecraft:knockback_resistance"), 0.6, AddValue, "+60% attribute.name.knockback_resistance [+0.6]", "blue");
        reads(of("minecraft:burning_time"), 0.5, AddMultipliedBase, "+50% attribute.name.burning_time [+0.5x]", "red");
        reads(of("minecraft:scale"), 0.5, AddMultipliedBase, "+50% attribute.name.scale [+0.5x]", "gray");
        assert_eq!(says(Gives::Slots("ring".into()), 1.0, AddValue, false).0, "curios.modifiers.slots.plus");
        assert_eq!(says(Gives::Slots("ring".into()), 2.0, AddValue, false).0, "curios.modifiers.slots.plus.multiple");
        assert_eq!(says(Gives::Slots("ring".into()), -2.0, AddValue, false).0, "curios.modifiers.slots.take");
    }

    /// Another mod's attribute, with what that mod says about how it reads.
    #[test]
    fn a_bonus_for_an_attribute_that_a_mod_adds() {
        use AttributeOperation::{AddMultipliedTotal, AddValue};
        let gives = Gives::Attribute(Identifier::parse("magic:mana").unwrap());
        let reads = |display, sentiment, amount, operation| {
            let tooltip = mod_api::AttributeTooltip { display, base_modifier: None };
            let declared = AttributeDeclaration { mod_id: "magic".into(), id: "magic:mana".into(), default: 0.0, min: 0.0, max: 9.0, syncable: true, sentiment, tooltip };
            let text = super::told(&gives, Some(&declared), &AttributeModifier::new(Identifier::parse("a:b").unwrap(), amount, operation), false);
            (text.plain(), text.style.color.clone().unwrap())
        };
        let is = |text: &str, colour: &str| (text.to_string(), colour.to_string());
        assert_eq!(reads(AttributeDisplay::Ranged, Sentiment::Positive, 3.0, AddValue), is("+3 attribute.name.magic.mana", "blue"));
        assert_eq!(reads(AttributeDisplay::Percentage, Sentiment::Negative, 0.5, AddValue), is("+50% attribute.name.magic.mana", "red"));
        assert_eq!(reads(AttributeDisplay::Boolean, Sentiment::Neutral, 1.0, AddValue), is("Enables attribute.name.magic.mana", "gray"));
        assert_eq!(reads(AttributeDisplay::Boolean, Sentiment::Positive, -1.0, AddMultipliedTotal), is("Disables attribute.name.magic.mana", "red"));
    }

    #[test]
    fn a_slot_without_a_text() {
        assert_eq!(plain_name("left_RING"), "Left_ring");
    }

    #[test]
    fn the_same_things_stand_together() {
        let one = |id: &str, amount: f64| (Gives::Slots(id.into()), AttributeModifier::new(Identifier::parse("a:b").unwrap(), amount, AttributeOperation::AddValue));
        let all = grouped(vec![one("ring", 1.0), one("belt", 1.0), one("ring", 1.0), one("ring", 2.0)]);
        assert_eq!(all, [one("ring", 1.0), one("ring", 2.0), one("belt", 1.0)]);
    }
}
