//! What fits in which slot: `CuriosSlots`, `CuriosSlotTypes` and `CuriosApi.isStackValid`.
use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock, RwLock};

use mod_api::{EntityRef, Host, ItemStack};

use crate::slots::{CURIO, SlotType, Slots};

pub const ALL: &str = "curios:all";
pub const NONE: &str = "curios:none";
pub const TAG: &str = "curios:tag";
/// What isn't let into the slot `curio` for fitting somewhere else.
const GENERIC_EXCLUSIONS: &str = "curios:generic_exclusions";

/// `SlotContext`: one slot of one entity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slot<'a> {
    /// The kind of slot, such as `ring`.
    pub id: &'a str,
    /// None when only the kind of slot counts.
    pub wearer: Option<EntityRef>,
    pub index: i32,
    pub cosmetic: bool,
    /// Whether what is in it is drawn on the body.
    pub visible: bool,
}

impl<'a> Slot<'a> {
    /// A kind of slot, without anyone who has it.
    pub fn kind(id: &'a str) -> Self {
        Self { id, wearer: None, index: 0, cosmetic: false, visible: true }
    }
}

/// A rule that says whether a stack may be in a slot.
pub type Rule = Arc<dyn Fn(&dyn Host, Slot<'_>, &ItemStack) -> bool + Send + Sync>;

static RULES: LazyLock<RwLock<BTreeMap<String, Rule>>> = LazyLock::new(|| {
    let mut rules = BTreeMap::<String, Rule>::new();
    rules.insert(ALL.into(), Arc::new(|_, _, _| true));
    rules.insert(NONE.into(), Arc::new(|_, _, _| false));
    rules.insert(TAG.into(), Arc::new(|host, slot, stack| {
        in_tag(host, stack, &format!("curios:{}", slot.id)) || in_tag(host, stack, "curios:curio")
    }));
    RwLock::new(rules)
});

/// `registerPredicate`: a slot's file can name this rule under `validators`.
pub fn register_rule(name: &str, rule: Rule) {
    RULES.write().unwrap_or_else(|broken| broken.into_inner()).insert(name.into(), rule);
}

pub fn rule(name: &str) -> Option<Rule> {
    RULES.read().unwrap_or_else(|broken| broken.into_inner()).get(name).cloned()
}

pub fn in_tag(host: &dyn Host, stack: &ItemStack, tag: &str) -> bool {
    let Ok(tag) = mod_api::Identifier::parse(tag) else { return false };
    let tags = host.tags();
    tags.key(&tag).and_then(|tag| tags.is_in_tag(stack.item(), tag)).unwrap_or(false)
}

/// `ISlotType.isItemValid`: one rule that says yes is enough. A rule that nobody made says nothing.
pub fn fits(host: &dyn Host, kind: &SlotType, slot: Slot<'_>, stack: &ItemStack) -> bool {
    kind.validators.iter().filter_map(|name| rule(name)).any(|rule| rule(host, slot, stack))
}

/// `getItemSlotTypes`: the kinds of slots this stack may be in. With an entity only those that it has, but `curio` always.
pub fn kinds_for(host: &dyn Host, slots: &Slots, stack: &ItemStack, wearer: Option<(EntityRef, &str)>) -> Vec<Arc<SlotType>> {
    let known = match wearer {
        Some((_, kind)) => slots.of(kind),
        None => slots.types.values().cloned().collect(),
    };
    let entity = wearer.map(|(entity, _)| entity);
    let mut found: Vec<_> =
        known.into_iter().filter(|kind| fits(host, kind, Slot { wearer: entity, ..Slot::kind(&kind.id) }, stack)).collect();
    if !found.is_empty() && !found.iter().any(|kind| kind.id == CURIO) && !in_tag(host, stack, GENERIC_EXCLUSIONS) {
        found.extend(slots.get(CURIO).cloned());
    }
    found.sort_by(|one, other| crate::slots::java_order(&one.id, &other.id));
    found
}

/// `CuriosApi.isStackValid`, without making the whole list of the others.
pub fn is_valid(host: &dyn Host, slots: &Slots, stack: &ItemStack, slot: Slot<'_>, kind_of_wearer: &str) -> bool {
    if slot.id == CURIO {
        return kinds_for(host, slots, stack, slot.wearer.map(|entity| (entity, kind_of_wearer))).iter().any(|kind| kind.id == CURIO);
    }
    // It asks about the first slot of a kind, whichever it is about.
    let own = slots.get(slot.id).filter(|_| slots.entities.get(kind_of_wearer).is_some_and(|ids| ids.contains(slot.id)));
    own.is_some_and(|kind| fits(host, kind, Slot { wearer: slot.wearer, ..Slot::kind(slot.id) }, stack))
}
