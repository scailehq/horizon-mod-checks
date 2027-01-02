//! What a worn item gives its wearer: `CurioAttributeModifiers`, `SlotAttribute` and `SlotTypePredicate`.
use mod_api::__private::AttributeDeclaration;
use mod_api::{AttributeModifier, Compound, Host, Identifier, ItemStack, Tag};

use crate::curio;
use crate::inventory::modifier_from_nbt;
use crate::rules::Slot;
use crate::slots::{DropRule, SlotType, Slots};

/// The part of an item with its own bonuses.
pub const COMPONENT: &str = "curios:attribute_modifiers";

/// What a bonus changes: something of the wearer, or how many slots of a kind they have.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Gives {
    Attribute(Identifier),
    Slots(String),
}

/// `SlotTypePredicate`: in which kinds of slots a bonus counts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Where {
    pub ids: Vec<String>,
    pub size: (Option<i32>, Option<i32>),
    pub drop_rule: Option<DropRule>,
    pub cosmetic: Option<bool>,
    pub render_toggle: Option<bool>,
}

impl Where {
    /// In these kinds of slots.
    pub fn slots(ids: &[&str]) -> Self {
        Self { ids: ids.iter().map(|id| (*id).into()).collect(), ..Self::default() }
    }

    /// One of the names has to be the slot's. The original wants every one, so there two different names never count (PORT.md,
    /// B66).
    pub fn matches(&self, slot: &SlotType) -> bool {
        (self.ids.is_empty() || self.ids.contains(&slot.id))
            && self.size.0.is_none_or(|least| slot.size >= least)
            && self.size.1.is_none_or(|most| slot.size <= most)
            && self.drop_rule.is_none_or(|rule| slot.drop_rule == rule)
            && self.cosmetic.is_none_or(|cosmetic| slot.cosmetic == cosmetic)
            && self.render_toggle.is_none_or(|toggle| slot.render_toggle == toggle)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Bonus {
    pub gives: Gives,
    pub modifier: AttributeModifier,
    pub slot: Where,
}

impl Bonus {
    fn named(&self, end: &str) -> Option<(Gives, AttributeModifier)> {
        let name = Identifier::parse(&format!("{}{end}", self.modifier.id)).ok()?;
        Some((self.gives.clone(), AttributeModifier::new(name, self.modifier.amount, self.modifier.operation)))
    }
}

/// `CurioAttributeModifiers`.
#[derive(Clone, Debug, PartialEq)]
pub struct Bonuses {
    pub list: Vec<Bonus>,
    pub in_tooltip: bool,
}

impl Default for Bonuses {
    fn default() -> Self {
        Self { list: Vec::new(), in_tooltip: true }
    }
}

fn text(tag: &Tag) -> Option<String> {
    if let Tag::String(text) = tag { Some(text.to_string_lossy()) } else { None }
}

fn texts(tag: &Tag) -> Option<Vec<String>> {
    match tag {
        Tag::List(tags) => tags.iter().map(text).collect(),
        _ => Some(vec![text(tag)?]),
    }
}

fn whole(tag: &Tag) -> Option<i32> {
    match tag {
        Tag::Int(value) => Some(*value),
        Tag::Byte(value) => Some((*value).into()),
        Tag::Short(value) => Some((*value).into()),
        Tag::Long(value) => Some(*value as i32),
        _ => None,
    }
}

fn truth(tag: &Tag) -> Option<bool> {
    whole(tag).map(|value| value != 0)
}

/// Not there is fine, wrong is not.
fn optional<T>(saved: &Compound, name: &str, read: impl Fn(&Tag) -> Option<T>) -> Option<Option<T>> {
    match saved.get(&name.into()) {
        Some(tag) => read(tag).map(Some),
        None => Some(None),
    }
}

impl Where {
    fn read(tag: &Tag) -> Option<Self> {
        let Tag::Compound(saved) = tag else { return Some(Self { ids: texts(tag)?, ..Self::default() }) };
        let size = |tag: &Tag| match tag {
            Tag::Compound(bounds) => Some((optional(bounds, "min", whole)?, optional(bounds, "max", whole)?)),
            _ => whole(tag).map(|exactly| (Some(exactly), Some(exactly))),
        };
        Some(Self {
            ids: optional(saved, "id", texts)?.unwrap_or_default(),
            size: optional(saved, "size", size)?.unwrap_or_default(),
            drop_rule: optional(saved, "drop_rule", |tag| DropRule::named(&text(tag)?))?,
            cosmetic: optional(saved, "add_cosmetic", truth)?,
            render_toggle: optional(saved, "render_toggle", truth)?,
        })
    }
}

/// `SlotAttribute.CODEC`, after the game's own names: what no one knows gives slots `curio`.
fn gives(name: &str, slots: &Slots, known: &dyn Fn(&str) -> bool) -> Option<Gives> {
    let name = Identifier::parse(name).ok()?;
    if known(&name.to_string()) {
        return Some(Gives::Attribute(name));
    }
    let own = name.namespace().starts_with(crate::ID) && slots.get(name.path()).is_some();
    Some(Gives::Slots(if own { name.path().into() } else { crate::slots::CURIO.into() }))
}

impl Bonuses {
    /// What the item's own part says. `known` says whether the game has an attribute with this name.
    pub fn read(tag: &Tag, slots: &Slots, known: &dyn Fn(&str) -> bool) -> Option<Self> {
        let entry = |tag: &Tag| {
            let Tag::Compound(saved) = tag else { return None };
            Some(Bonus {
                gives: gives(&text(saved.get(&"type".into())?)?, slots, known)?,
                modifier: modifier_from_nbt(saved)?,
                slot: optional(saved, "slot", Where::read)?.unwrap_or_default(),
            })
        };
        let list = |tag: &Tag| if let Tag::List(tags) = tag { tags.iter().map(entry).collect() } else { None };
        match tag {
            Tag::Compound(saved) => Some(Self {
                list: list(saved.get(&"modifiers".into())?)?,
                in_tooltip: optional(saved, "show_in_tooltip", truth)?.unwrap_or(true),
            }),
            _ => Some(Self { list: list(tag)?, in_tooltip: true }),
        }
    }

    pub fn with(mut self, gives: Gives, modifier: AttributeModifier, slot: Where) -> Self {
        self.list.push(Bonus { gives, modifier, slot });
        self
    }

    /// Those that count in this slot, with the names they get there.
    pub fn in_slot(&self, slot: Slot<'_>, slots: &Slots) -> Vec<(Gives, AttributeModifier)> {
        self.named(slot.id, &format!("/{}/{}", slot.id, slot.index), slots)
    }

    /// The same for a kind of slot, as the tooltip shows it.
    pub fn in_kind(&self, id: &str, slots: &Slots) -> Vec<(Gives, AttributeModifier)> {
        self.named(id, &format!("/{id}"), slots)
    }

    /// All that can have counted in this slot, also when it's of another kind by now, or gone.
    pub fn from_slot(&self, slot: Slot<'_>) -> Vec<(Gives, AttributeModifier)> {
        self.list.iter().filter_map(|bonus| bonus.named(&format!("/{}/{}", slot.id, slot.index))).collect()
    }

    fn named(&self, id: &str, end: &str, slots: &Slots) -> Vec<(Gives, AttributeModifier)> {
        let Some(kind) = slots.get(id) else { return Vec::new() };
        self.list.iter().filter(|bonus| bonus.slot.matches(kind)).filter_map(|bonus| bonus.named(end)).collect()
    }
}

/// What the stack's own part says, or else what every item of its kind has.
fn part(host: &dyn Host, stack: &ItemStack) -> Option<Tag> {
    let changed = stack.components().map(|components| components.as_nbt());
    if changed.is_some_and(|parts| parts.contains_key(&format!("!{COMPONENT}").as_str().into())) {
        return None;
    }
    let own = changed.and_then(|parts| parts.get(&COMPONENT.into())).cloned();
    own.or_else(|| host.item_default_component(stack.item(), COMPONENT))
}

/// An attribute that a mod adds. Horizon's list of attributes doesn't name those (docs/how-to/horizon.md).
pub fn added(name: &str) -> Option<&'static AttributeDeclaration> {
    mod_api::__private::attribute_declarations().iter().find(|attribute| attribute.id == name)
}

/// `ICurioItem.getAttributeModifiers`: the item's own part, or else what its mod says, and then what others change.
pub fn of(host: &dyn Host, slots: &Slots, stack: &ItemStack) -> Bonuses {
    let known = |name: &str| host.registry_entry("minecraft:attribute", name).is_some() || added(name).is_some();
    let own = part(host, stack).and_then(|tag| Bonuses::read(&tag, slots, &known)).unwrap_or_default();
    let mut bonuses = own;
    if bonuses.list.is_empty() {
        bonuses = curio::of(stack).map(|curio| curio.bonuses(stack)).unwrap_or_default();
    }
    curio::listeners().iter().for_each(|listener| listener.bonuses(stack, &mut bonuses));
    bonuses
}

#[cfg(test)]
#[path = "attributes_tests.rs"]
mod tests;
