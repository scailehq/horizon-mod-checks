//! Tries what other mods can ask of Curios: `../README.md`. The same as `../neoforge/testcurios/TestCurios.java`.
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, OnceLock};

use curios::attributes::{Bonuses, Gives, Where};
use curios::curio::{self, Change, Curio, DropRules, Listener};
use curios::inventory::Worn;
use curios::rules::Slot;
use curios::slots::DropRule;
use mod_api::*;

#[derive(Default)]
struct TestCurios;

/// Tells every player, with the wearer's name in front. What is worn by others isn't told.
fn say(host: &mut dyn ServerHost, wearer: Option<EntityRef>, text: &str) {
    let player = wearer.and_then(|wearer| host.living(wearer)).and_then(|living| living.player(host));
    if let Some(name) = player.and(wearer).and_then(|wearer| wearer.name(host)) {
        let _ = host.messages().broadcast(Text::literal(format!("{name}: {text}")));
    }
}

fn at(slot: Slot<'_>) -> String {
    format!("{}{}{}{}", slot.id, slot.index, if slot.cosmetic { "c" } else { "" }, if slot.visible { "" } else { "h" })
}

fn name(host: &dyn Host, stack: Option<&ItemStack>) -> String {
    stack.map_or("-".into(), |stack| format!("{}*{}", stack.item().id(host).to_string().replace("minecraft:", ""), stack.count()))
}

fn modifier(id: &str, amount: f64, operation: AttributeOperation) -> AttributeModifier {
    AttributeModifier::new(Identifier::parse(&format!("t:{id}")).unwrap(), amount, operation)
}

fn attribute(name: &str) -> Gives {
    Gives::Attribute(Identifier::parse(&format!("minecraft:{name}")).unwrap())
}

struct Brings(Bonuses);
impl Curio for Brings {
    fn bonuses(&self, _: &ItemStack) -> Bonuses {
        self.0.clone()
    }
}

struct Luck;
impl Curio for Luck {
    fn fortune(&self, _: Slot<'_>, _: &ItemStack) -> i32 {
        10
    }
    fn looting(&self, _: Slot<'_>, _: &ItemStack) -> i32 {
        10
    }
}

struct Mask;
impl Curio for Mask {
    fn hides_from_endermen(&self, _: &dyn Host, _: Slot<'_>, _: EntityRef, _: &ItemStack) -> bool {
        true
    }
}

struct Gold;
impl Curio for Gold {
    fn calms_piglins(&self, _: &dyn Host, _: Slot<'_>, _: &ItemStack) -> bool {
        true
    }
}

struct Feather;
impl Curio for Feather {
    fn walks_on_powder_snow(&self, _: &dyn Host, _: Slot<'_>, _: &ItemStack) -> bool {
        true
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Leather,
    Foot,
    Rod,
    Emerald,
}

/// Tells what happens to it.
struct Talks(Kind);

impl Talks {
    fn switch(&self, host: &mut dyn ServerHost, slot: Slot<'_>, on: bool) {
        if self.0 == Kind::Rod
            && let Some(wearer) = slot.wearer
        {
            curios::api::set_active(host, wearer, "charm", 0, on);
        }
    }
}

impl Curio for Talks {
    fn ticks(&self) -> bool {
        true
    }
    fn tick(&self, host: &mut dyn ServerHost, slot: Slot<'_>, stack: &mut ItemStack) {
        if let Some(wearer) = slot.wearer {
            let text = format!("{} {}", at(slot), name(host, Some(stack)));
            TICKING.lock().unwrap().entry(wearer.id()).or_default().insert(text);
        }
    }
    fn on_equip(&self, host: &mut dyn ServerHost, slot: Slot<'_>, before: Option<&ItemStack>, stack: &mut ItemStack) {
        let text = format!("on {} {} to {}", at(slot), name(host, before), name(host, Some(stack)));
        say(host, slot.wearer, &text);
        self.switch(host, slot, false);
    }
    fn on_unequip(&self, host: &mut dyn ServerHost, slot: Slot<'_>, now: Option<&ItemStack>, stack: &ItemStack) {
        let text = format!("off {} {} to {}", at(slot), name(host, Some(stack)), name(host, now));
        say(host, slot.wearer, &text);
        self.switch(host, slot, true);
    }
    fn on_state_change(&self, host: &mut dyn ServerHost, slot: Slot<'_>, before: &ItemStack, stack: &mut ItemStack) {
        let text = format!("state {} {} to {}", at(slot), name(host, Some(before)), name(host, Some(stack)));
        say(host, slot.wearer, &text);
    }
    fn can_unequip(&self, _: &dyn Host, _: Slot<'_>, _: &ItemStack) -> bool {
        self.0 != Kind::Foot
    }
    fn can_equip_from_use(&self, _: &dyn Host, _: Slot<'_>, _: &ItemStack) -> bool {
        self.0 == Kind::Leather
    }
    fn drop_rule(&self, _: &dyn Host, _: Slot<'_>, _: &HurtSource<'_>, _: bool, _: &ItemStack) -> DropRule {
        if self.0 == Kind::Leather { DropRule::AlwaysKeep } else { DropRule::Default }
    }
    fn bonuses(&self, _: &ItemStack) -> Bonuses {
        match self.0 {
            Kind::Emerald => Bonuses::default().with(attribute("armor"), modifier("em", 4.0, AttributeOperation::AddValue), Where::slots(&["charm"])),
            _ => Bonuses::default(),
        }
    }
}

struct Listens {
    coal: ItemKey,
    paper: ItemKey,
}

impl Listener for Listens {
    fn can_equip(&self, _: &dyn Host, slot: Slot<'_>, stack: &ItemStack, _: bool) -> Option<bool> {
        (stack.item() == self.coal).then_some(slot.index != 1)
    }
    fn changed(&self, host: &mut dyn ServerHost, slot: Slot<'_>, from: Option<&ItemStack>, to: Option<&ItemStack>, change: Change) {
        let what = match change {
            Change::Item => "change",
            Change::State => "switch",
        };
        let text = format!("{what} {} {} to {}", at(slot), name(host, from), name(host, to));
        say(host, slot.wearer, &text);
    }
    fn drop_rules(&self, host: &mut dyn ServerHost, wearer: EntityRef, _: &Worn, _: &HurtSource<'_>, hit: bool, rules: &mut DropRules) {
        say(host, Some(wearer), &format!("rules {hit}"));
        let paper = self.paper;
        rules.push((Box::new(move |stack| stack.item() == paper), DropRule::Destroy));
    }
    fn drops(&self, host: &mut dyn ServerHost, wearer: EntityRef, _: &HurtSource<'_>, drops: &mut Vec<ItemDrop>, _: bool) -> bool {
        let all: Vec<String> = drops.iter().map(|drop| name(host, Some(&drop.stack))).collect();
        say(host, Some(wearer), &format!("drops [{}]", all.join(", ")));
        true
    }
}

/// Everything that is worn, kind by kind: the number of slots, what is in them, the cosmetics, the closed eyes, the slots that are off, and the
/// lasting extra slots.
fn all(host: &dyn Host, worn: &Worn) -> String {
    let off = |states: &[bool]| states.iter().map(|on| if *on { '1' } else { '0' }).collect::<String>();
    let names = |stacks: &[Option<ItemStack>]| stacks.iter().map(|stack| name(host, stack.as_ref())).collect::<Vec<_>>().join(" ");
    let kinds = worn.handlers.iter().map(|kind| {
        let mut lasting: Vec<String> = kind.permanent_modifiers().map(|one| format!("{}={}", one.id, one.amount)).collect();
        lasting.sort();
        let (stacks, cosmetics) = (names(&kind.stacks.now), names(&kind.cosmetics.now));
        format!("{} {}/{} [{stacks}] [{cosmetics}] {} {} {lasting:?}", kind.id, kind.size(), kind.base_size, off(&kind.renders), off(&kind.active))
    });
    kinds.collect::<Vec<_>>().join("; ")
}

/// What ticks in the tick a wearer is in right now. It goes to `TICKED` when that wearer's tick ends. Not at the start of the server's tick: each
/// region has its own, and emptied the lists of the others halfway.
static TICKING: Mutex<BTreeMap<u32, BTreeSet<String>>> = Mutex::new(BTreeMap::new());

/// What ticked in the last tick of each wearer.
static TICKED: Mutex<BTreeMap<u32, BTreeSet<String>>> = Mutex::new(BTreeMap::new());

static HELMET: OnceLock<ItemKey> = OnceLock::new();

#[horizon_mod]
impl Hooks for TestCurios {
    fn entity_tick_listened(&self, _: &mut dyn ServerHost, event: &mut EntityTickListenedEvent) {
        event.listened = true;
    }

    /// Curios comes first here, because this mod needs it.
    fn entity_tick_post(&self, _: &mut dyn ServerHost, event: &mut EntityTickPostEvent<'_>) {
        if event.kind != "minecraft:player" {
            return; // nothing asks about others, and the speed check counts what this costs as if it were Curios'
        }
        let id = event.entity;
        let ticked = TICKING.lock().unwrap().remove(&id);
        let mut all = TICKED.lock().unwrap();
        match ticked {
            Some(ticked) => drop(all.insert(id, ticked)),
            None => drop(all.remove(&id)),
        }
    }

    fn register_commands(&self, _: &mut dyn ServerHost, event: &mut RegisterCommandsEvent<'_>) {
        event.commands.push(Command::op("worn <who:entity>", 2));
    }

    fn run_mod_command(&self, host: &mut dyn ServerHost, event: &mut RunModCommandEvent<'_>) -> Flow {
        let ["worn"] = event.command.literals[..].iter().map(String::as_str).collect::<Vec<_>>()[..] else { return Flow::Continue };
        let Some(CommandArgumentValue::Entity(wearer)) = event.command.argument("who") else { return Flow::Continue };
        let worn = curios::api::worn(host, *wearer).map(|worn| all(host, &worn)).unwrap_or_default();
        let ticked = TICKED.lock().unwrap().get(&wearer.id()).cloned().unwrap_or_default();
        let ticked = ticked.into_iter().collect::<Vec<_>>().join(", ");
        let _ = host.commands().feedback(Text::literal(format!("{worn}. Ticks: [{ticked}]")));
        Flow::Cancel
    }

    fn item_attribute_modifier(&self, event: &mut ItemAttributeModifierEvent<'_>) {
        if HELMET.get() == Some(&event.stack.item()) {
            event.modifiers.add(Identifier::parse("curios:charm").unwrap(), modifier("h", 3.0, AttributeOperation::AddValue), EquipmentSlotGroup::Head);
        }
    }

    fn register(&self, registrar: &mut dyn Registrar, _: &RegistrationContext) {
        registrar.declare_attribute("thing", 0.0, 0.0, 100.0, true, Sentiment::Positive, AttributeTooltip::default()).expect("an attribute of its own");
        registrar.modify_entity_attributes("minecraft:player", vec![("testcurios:thing".into(), None)]).expect("players have it");
        let _ = HELMET.set(registrar.item_key("minecraft:chainmail_helmet"));
        curio::listen(Arc::new(Listens { coal: registrar.item_key("minecraft:coal"), paper: registrar.item_key("minecraft:paper") }));
        let mut add = |id: &str, curio: Arc<dyn Curio>| curio::register(registrar.item_key(&format!("minecraft:{id}")), curio);
        for (id, kind) in [("leather", Kind::Leather), ("rabbit_foot", Kind::Foot), ("blaze_rod", Kind::Rod), ("emerald", Kind::Emerald)] {
            add(id, Arc::new(Talks(kind)));
        }
        add("iron_ingot", Arc::new(Luck));
        add("copper_ingot", Arc::new(Mask));
        add("gold_nugget", Arc::new(Gold));
        add("feather", Arc::new(Feather));
        let ring = || Where::slots(&["ring"]);
        let charms = |id: &str, amount, operation| Bonuses::default().with(Gives::Slots("charm".into()), modifier(id, amount, operation), ring());
        let quartz = charms("x", 2.0, AttributeOperation::AddValue);
        add("quartz", Arc::new(Brings(quartz.with(attribute("luck"), modifier("l", 3.0, AttributeOperation::AddValue), ring()))));
        add("flint", Arc::new(Brings(charms("m", 1.0, AttributeOperation::AddMultipliedTotal))));
        add("brick", Arc::new(Brings(charms("m", 0.5, AttributeOperation::AddMultipliedTotal))));
        let both = Bonuses::default().with(attribute("luck"), modifier("two", 5.0, AttributeOperation::AddValue), Where::slots(&["ring", "charm"]));
        add("nether_brick", Arc::new(Brings(both)));
    }
}
