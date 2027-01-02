//! What an entity wears: `CurioInventory`, `CurioStacksHandler` and `DynamicStackHandler`, without what other mods hear of
//! it. That is in `server.rs`.
use std::collections::BTreeSet;
use std::sync::{Arc, LazyLock};

use mod_api::{
    AttachmentCodec, AttachmentError, AttachmentType, AttributeModifier, AttributeOperation, Compound, ITEM_STACKS,
    Identifier, ItemResource, ItemStack, Tag,
};

use crate::slots::{DropRule, SlotType, Slots};

pub type Stack = Option<ItemStack>;

/// The stacks of one kind of slot, and what was there when its wearer was last told about changes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stacks {
    pub now: Vec<Stack>,
    pub before: Vec<Stack>,
}

impl Stacks {
    fn new(size: usize) -> Self {
        Self { now: vec![None; size], before: vec![None; size] }
    }

    pub fn get(&self, index: usize) -> Option<&ItemStack> {
        self.now.get(index)?.as_ref()
    }

    fn resize(&mut self, size: usize) {
        self.now.resize(size, None);
        self.before.resize(size, None);
    }

    /// `ItemStackHandler.serialize`.
    fn write(&self) -> Compound {
        let mut items = Vec::new();
        for (index, stack) in self.now.iter().enumerate() {
            if let Some(mut saved) = stack.as_ref().and_then(stack_to_nbt) {
                // An unsigned byte, as the game itself saves a slot. The original loses what is beyond.
                saved.insert("Slot".into(), if index < 256 { Tag::Byte(index as u8 as i8) } else { Tag::Int(index as i32) });
                items.push(Tag::Compound(saved));
            }
        }
        let mut out = Compound::new();
        out.insert("Size".into(), Tag::Int(self.now.len() as i32));
        out.insert("Items".into(), Tag::List(items));
        out
    }

    /// `ItemStackHandler.deserialize`: everything in it is empty first.
    fn read(&mut self, saved: &Compound) {
        let size = int(saved, "Size").unwrap_or(self.now.len() as i32).max(0) as usize;
        self.now = vec![None; size.min(MOST)];
        for item in list(saved, "Items") {
            let Tag::Compound(item) = item else { continue };
            let index = match item.get(&"Slot".into()) {
                Some(Tag::Byte(index)) => Some(i32::from(*index as u8)),
                _ => int(item, "Slot"),
            };
            if let Some(index) = index.and_then(|index| usize::try_from(index).ok())
                && let Some(place) = self.now.get_mut(index)
            {
                *place = stack_from_nbt(item);
            }
        }
    }
}

/// More slots of one kind than this aren't made: they couldn't be saved.
const MOST: usize = 4096;

/// A stack as `{id, count, components}`. None when its item isn't known.
pub fn stack_to_nbt(stack: &ItemStack) -> Option<Compound> {
    let list = vec![Some((ItemResource::of(stack), stack.count()))];
    let saved = (ITEM_STACKS.encode)(&list).ok()?;
    let Some(Tag::Compound(entry)) = self::list(&saved, "stacks").first() else { return None };
    let mut entry = entry.clone();
    entry.remove(&"Slot".into());
    Some(entry)
}

pub fn stack_from_nbt(saved: &Compound) -> Stack {
    let mut entry = saved.clone();
    entry.insert("Slot".into(), Tag::Int(0));
    let mut whole = Compound::new();
    whole.insert("stacks".into(), Tag::List(vec![Tag::Compound(entry)]));
    let list = (ITEM_STACKS.decode)(&whole).ok()?;
    let (item, count) = list.into_iter().next()??;
    item.to_stack(count)
}

fn int(saved: &Compound, name: &str) -> Option<i32> {
    match saved.get(&name.into())? {
        Tag::Int(value) => Some(*value),
        Tag::Byte(value) => Some((*value).into()),
        Tag::Short(value) => Some((*value).into()),
        Tag::Long(value) => Some(*value as i32),
        _ => None,
    }
}

fn flag(saved: &Compound, name: &str) -> Option<bool> {
    int(saved, name).map(|value| value != 0)
}

fn list<'a>(saved: &'a Compound, name: &str) -> &'a [Tag] {
    match saved.get(&name.into()) {
        Some(Tag::List(tags)) => tags,
        _ => &[],
    }
}

fn flags(saved: &Compound, name: &str) -> Vec<bool> {
    match saved.get(&name.into()) {
        Some(Tag::ByteArray(bytes)) => bytes.iter().map(|byte| *byte != 0).collect(),
        Some(Tag::List(tags)) => tags.iter().map(|tag| matches!(tag, Tag::Byte(value) if *value != 0)).collect(),
        _ => Vec::new(),
    }
}

const OPERATIONS: [(&str, AttributeOperation); 3] = [
    ("add_value", AttributeOperation::AddValue),
    ("add_multiplied_base", AttributeOperation::AddMultipliedBase),
    ("add_multiplied_total", AttributeOperation::AddMultipliedTotal),
];

pub fn operation_named(name: &str) -> Option<AttributeOperation> {
    OPERATIONS.iter().find(|(known, _)| *known == name).map(|(_, operation)| *operation)
}

pub fn operation_name(operation: AttributeOperation) -> &'static str {
    OPERATIONS.iter().find(|(_, known)| *known == operation).map_or("add_value", |(name, _)| name)
}

pub fn modifier_to_nbt(modifier: &AttributeModifier) -> Compound {
    let mut out = Compound::new();
    out.insert("id".into(), Tag::String(modifier.id.to_string().as_str().into()));
    out.insert("amount".into(), Tag::Double(modifier.amount.to_bits()));
    out.insert("operation".into(), Tag::String(operation_name(modifier.operation).into()));
    out
}

pub fn modifier_from_nbt(saved: &Compound) -> Option<AttributeModifier> {
    let text = |name: &str| match saved.get(&name.into()) {
        Some(Tag::String(text)) => Some(text.to_string_lossy()),
        _ => None,
    };
    let amount = match saved.get(&"amount".into())? {
        Tag::Double(amount) => f64::from_bits(*amount),
        Tag::Float(amount) => f32::from_bits(*amount).into(),
        Tag::Long(amount) => *amount as f64,
        _ => int(saved, "amount")?.into(),
    };
    Some(AttributeModifier::new(Identifier::parse(&text("id")?).ok()?, amount, operation_named(&text("operation")?)?))
}

/// One wrong one and Java reads none of them.
fn modifiers(saved: &Compound, name: &str) -> Vec<AttributeModifier> {
    let read = |tag: &Tag| if let Tag::Compound(tag) = tag { modifier_from_nbt(tag) } else { None };
    list(saved, name).iter().map(read).collect::<Option<_>>().unwrap_or_default()
}

/// All slots of one kind that one entity has: `CurioStacksHandler`.
#[derive(Clone, Debug, PartialEq)]
pub struct Handler {
    pub id: String,
    pub base_size: i32,
    pub stacks: Stacks,
    pub cosmetics: Stacks,
    /// Whether each one is drawn on the body.
    pub renders: Vec<bool>,
    pub active: Vec<bool>,
    pub active_before: Vec<bool>,
    pub visible: bool,
    pub cosmetic: bool,
    pub toggle_render: bool,
    pub drop_rule: DropRule,
    /// What makes it bigger or smaller, by name.
    modifiers: Vec<AttributeModifier>,
    /// The names of those that are saved.
    permanent: BTreeSet<String>,
    /// Those that count. The original keeps them apart, and one that comes again with another amount counts twice here.
    counting: Vec<AttributeModifier>,
    /// Whether the size must be worked out again, and whether that may be done yet.
    pub(crate) stale: bool,
    pub(crate) ready: bool,
}

/// What gave extra slots while an entity was loaded. It goes away in the first tick.
pub fn size_shift() -> &'static Identifier {
    static NAME: LazyLock<Identifier> = LazyLock::new(|| Identifier::parse("curios:size_shift").expect("a right name"));
    &NAME
}

impl Handler {
    pub fn new(slot: &SlotType) -> Self {
        let size = usize::try_from(slot.size).unwrap_or(0).min(MOST);
        Self {
            base_size: slot.size,
            stacks: Stacks::new(size),
            cosmetics: Stacks::new(size),
            renders: vec![true; size],
            active: vec![true; size],
            active_before: vec![true; size],
            visible: slot.native_gui,
            cosmetic: slot.cosmetic,
            toggle_render: slot.render_toggle,
            drop_rule: slot.drop_rule,
            ..Self::empty(&slot.id)
        }
    }

    /// One slot, as the original makes it before it reads what was saved.
    fn empty(id: &str) -> Self {
        Self {
            id: id.into(),
            base_size: 1,
            stacks: Stacks::new(1),
            cosmetics: Stacks::new(1),
            renders: vec![true],
            active: vec![true],
            active_before: vec![true],
            visible: true,
            cosmetic: false,
            toggle_render: true,
            drop_rule: DropRule::Default,
            modifiers: Vec::new(),
            permanent: BTreeSet::new(),
            counting: Vec::new(),
            stale: false,
            ready: false,
        }
    }

    pub fn size(&self) -> usize {
        self.stacks.now.len()
    }

    pub fn is_active(&self, index: usize) -> bool {
        self.active.get(index).copied().unwrap_or(false)
    }

    /// Slots without an own state count as active when something is looked for: `findFirstCurio`.
    pub fn is_inactive(&self, index: usize) -> bool {
        self.active.get(index) == Some(&false)
    }

    pub fn is_drawn(&self, index: usize) -> bool {
        self.renders.get(index).copied().unwrap_or(false)
    }

    pub fn modifiers(&self) -> &[AttributeModifier] {
        &self.modifiers
    }

    pub fn permanent_modifiers(&self) -> impl Iterator<Item = &AttributeModifier> {
        self.modifiers.iter().filter(|modifier| self.permanent.contains(&modifier.id.to_string()))
    }

    /// `addTransientModifier`: in place of the one with that name, but see `counting`.
    pub fn add_transient(&mut self, modifier: AttributeModifier) {
        match self.modifiers.iter_mut().find(|known| known.id == modifier.id) {
            Some(known) => *known = modifier.clone(),
            None => self.modifiers.push(modifier.clone()),
        }
        if !self.counting.contains(&modifier) {
            self.counting.push(modifier);
        }
        self.stale = true;
    }

    pub fn add_permanent(&mut self, modifier: AttributeModifier) {
        self.permanent.insert(modifier.id.to_string());
        self.add_transient(modifier);
    }

    pub fn remove_modifier(&mut self, id: &Identifier) {
        let Some(place) = self.modifiers.iter().position(|known| known.id == *id) else { return };
        let gone = self.modifiers.remove(place);
        self.permanent.remove(&id.to_string());
        self.counting.retain(|known| known.operation != gone.operation || known.id != *id);
        self.stale = true;
    }

    pub fn clear_modifiers(&mut self) {
        for id in self.modifiers.iter().map(|modifier| modifier.id.clone()).collect::<Vec<_>>() {
            self.remove_modifier(&id);
        }
    }

    fn copy_modifiers(&mut self, other: &Self) {
        self.modifiers.clear();
        self.counting.clear();
        self.permanent.clear();
        other.modifiers.iter().for_each(|modifier| self.add_transient(modifier.clone()));
        self.permanent.clone_from(&other.permanent);
    }

    /// The size its modifiers give it. The original forgets the 1 in the last line, so +50% halves it there (PORT.md, B62).
    fn wanted(&self) -> f64 {
        let of = |operation| self.counting.iter().filter(move |known| known.operation == operation).map(|known| known.amount);
        let base = f64::from(self.base_size);
        let mut size = of(AttributeOperation::AddValue).fold(base, |sum, amount| sum + amount);
        size = of(AttributeOperation::AddMultipliedBase).fold(size, |sum, amount| sum + base * amount);
        size = of(AttributeOperation::AddMultipliedTotal).fold(size, |sum, amount| sum * (1.0 + amount));
        // Java's `Math.max(0, NaN)` is NaN, and `(int) NaN` is 0.
        size.max(0.0)
    }

    /// The new size, when it's time to change it. The caller takes out what doesn't fit first.
    pub(crate) fn next_size(&mut self) -> Option<usize> {
        if !self.ready || !std::mem::take(&mut self.stale) {
            return None;
        }
        let wanted = self.wanted();
        (wanted != self.size() as f64).then_some((wanted as usize).min(MOST))
    }

    pub(crate) fn resize(&mut self, size: usize) {
        if size == self.size() {
            return;
        }
        self.stacks.resize(size);
        self.cosmetics.resize(size);
        self.renders.resize(size, true);
        self.active.resize(size, true);
        self.active_before.clone_from(&self.active);
    }

    pub fn write(&self, for_client: bool) -> Compound {
        let mut out = Compound::new();
        let flags = |flags: &[bool]| Tag::List(flags.iter().map(|flag| Tag::Byte((*flag).into())).collect());
        out.insert("Identifier".into(), Tag::String(self.id.as_str().into()));
        out.insert("BaseSize".into(), Tag::Int(self.base_size));
        out.insert("Size".into(), Tag::Int(self.size() as i32));
        out.insert("Stacks".into(), Tag::Compound(self.stacks.write()));
        out.insert("Cosmetics".into(), Tag::Compound(self.cosmetics.write()));
        out.insert("Renders".into(), flags(&self.renders));
        out.insert("ActiveStates".into(), flags(&self.active));
        out.insert("Cosmetic".into(), Tag::Byte(self.cosmetic.into()));
        out.insert("Visible".into(), Tag::Byte(self.visible.into()));
        out.insert("ToggleRender".into(), Tag::Byte(self.toggle_render.into()));
        out.insert("DropRule".into(), Tag::String(self.drop_rule.name().into()));
        if for_client {
            let all = self.modifiers.iter().map(|known| Tag::Compound(modifier_to_nbt(known))).collect();
            out.insert("Modifiers".into(), Tag::List(all));
        } else {
            let kept = self.permanent_modifiers().map(|known| Tag::Compound(modifier_to_nbt(known))).collect();
            out.insert("PermanentModifiers".into(), Tag::List(kept));
        }
        out
    }

    pub fn read(id: &str, saved: &Compound) -> Self {
        let mut read = Self::empty(id);
        read.base_size = int(saved, "BaseSize").unwrap_or(read.base_size);
        read.resize((int(saved, "Size").unwrap_or(1).max(0) as usize).min(MOST));
        if let Some(Tag::Compound(stacks)) = saved.get(&"Stacks".into()) {
            read.stacks.read(stacks);
        }
        if let Some(Tag::Compound(stacks)) = saved.get(&"Cosmetics".into()) {
            read.cosmetics.read(stacks);
        }
        for (name, own) in [("Renders", &mut read.renders), ("ActiveStates", &mut read.active)] {
            own.iter_mut().zip(flags(saved, name)).for_each(|(own, saved)| *own = saved);
        }
        read.cosmetic = flag(saved, "Cosmetic").unwrap_or(read.cosmetic);
        read.visible = flag(saved, "Visible").unwrap_or(read.visible);
        read.toggle_render = flag(saved, "ToggleRender").unwrap_or(read.toggle_render);
        if let Some(Tag::String(rule)) = saved.get(&"DropRule".into()) {
            read.drop_rule = DropRule::named(&rule.to_string_lossy()).unwrap_or(read.drop_rule);
        }
        modifiers(saved, "PermanentModifiers").into_iter().for_each(|known| read.add_permanent(known));
        modifiers(saved, "Modifiers").into_iter().for_each(|known| read.add_transient(known));
        // `size` is the one of its stacks from now on, whatever `Size` said.
        read
    }
}

/// Everything an entity wears: `CurioInventory`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Worn {
    /// In the order the slots show.
    pub handlers: Vec<Handler>,
    /// What had to go. Its wearer gets it back in the next tick.
    pub invalid: Vec<ItemStack>,
    /// The slots whose size or modifiers the players around must hear of.
    pub updates: BTreeSet<String>,
    /// Whether the slots were compared with the ones this entity should have.
    pub configured: bool,
}

impl Worn {
    pub fn get(&self, id: &str) -> Option<&Handler> {
        self.handlers.iter().find(|handler| handler.id == id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut Handler> {
        self.handlers.iter_mut().find(|handler| handler.id == id)
    }

    /// `loadInventoryConfiguration`: the slots that this entity should have now, with what was in the old ones. `fits` says
    /// whether a stack may be in a slot: its name, its number, whether it's drawn, and the stack.
    ///
    /// A kind that had more slots than it starts with keeps them, with what is in them, until the first tick is over. By then
    /// the worn things gave their slots again, and [`crate::server::settle`] takes what is still too many. The original
    /// empties them here, so what is worn in a slot that another worn thing gives falls out each time (PORT.md, B61).
    pub fn configure(&mut self, slots: &Slots, kind: &str, mut fits: impl FnMut(&Self, &str, usize, &ItemStack) -> bool) {
        let mut handlers: Vec<Handler> = slots.of(kind).iter().map(|slot| Handler::new(slot)).collect();
        for before in std::mem::take(&mut self.handlers) {
            let Some(place) = handlers.iter().position(|handler| handler.id == before.id) else {
                let pairs = before.stacks.now.into_iter().zip(before.cosmetics.now);
                self.invalid.extend(pairs.flat_map(|(stack, cosmetic)| [stack, cosmetic]).flatten());
                continue;
            };
            let mut handler = handlers[place].clone();
            let (new, old) = (handler.size(), before.size());
            handler.copy_modifiers(&before);
            if new != old {
                handler.add_transient(AttributeModifier::new(size_shift().clone(), old as f64 - new as f64, AttributeOperation::AddValue));
            }
            handler.resize(new.max(old));
            handler.renders.iter_mut().zip(&before.renders).for_each(|(own, old)| *own = *old);
            handler.active.iter_mut().zip(&before.active).for_each(|(own, old)| *own = *old);
            let id = handler.id.clone();
            let pairs = before.stacks.now.into_iter().zip(before.cosmetics.now);
            for (index, (stack, cosmetic)) in pairs.enumerate() {
                // The original asks the ordinary slot about both.
                if let Some(stack) = stack {
                    if fits(self, &id, index, &stack) {
                        handler.stacks.now[index] = Some(stack);
                    } else {
                        self.invalid.push(stack);
                    }
                }
                if let Some(stack) = cosmetic {
                    if fits(self, &id, index, &stack) {
                        handler.cosmetics.now[index] = Some(stack);
                    } else {
                        self.invalid.push(stack);
                    }
                }
            }
            self.updates.insert(id);
            handlers[place] = handler;
        }
        handlers.iter_mut().for_each(|handler| handler.ready = true);
        self.handlers = handlers;
        self.configured = true;
    }

    pub fn write(&self, for_client: bool) -> Compound {
        let entry = |handler: &Handler| {
            let mut entry = Compound::new();
            entry.insert(handler.id.as_str().into(), Tag::Compound(handler.write(for_client)));
            Tag::Compound(entry)
        };
        let mut out = Compound::new();
        out.insert("Curios".into(), Tag::List(self.handlers.iter().map(entry).collect()));
        out
    }

    pub fn read(saved: &Compound) -> Self {
        let mut read = Self::default();
        for entry in list(saved, "Curios") {
            let Tag::Compound(entry) = entry else { continue };
            for (id, tag) in entry {
                let id = id.to_string_lossy();
                if !id.is_empty() {
                    let empty = Compound::new();
                    read.handlers.push(Handler::read(&id, if let Tag::Compound(tag) = tag { tag } else { &empty }));
                }
            }
        }
        read
    }

    /// `saveInventory`.
    pub fn save_items(&mut self, clear: bool) -> Vec<Tag> {
        let save = |handler: &mut Handler| {
            let mut saved = Compound::new();
            saved.insert("Stacks".into(), Tag::Compound(handler.stacks.write()));
            saved.insert("Cosmetics".into(), Tag::Compound(handler.cosmetics.write()));
            saved.insert("Identifier".into(), Tag::String(handler.id.as_str().into()));
            if clear {
                handler.stacks.now.fill(None);
                handler.cosmetics.now.fill(None);
            }
            Tag::Compound(saved)
        };
        self.handlers.iter_mut().map(save).collect()
    }

    /// `loadInventory`. What was saved for a slot where something is worn by now goes to the wearer. The original gives the
    /// worn item instead, leaves it in its slot too, and what was saved is gone (PORT.md, B60).
    pub fn load_items(&mut self, saved: &[Tag]) {
        for saved in saved {
            let Tag::Compound(saved) = saved else { continue };
            let Some(Tag::String(id)) = saved.get(&"Identifier".into()) else { continue };
            let Some(handler) = self.handlers.iter_mut().find(|handler| handler.id == id.to_string_lossy()) else { continue };
            let size = handler.size();
            for (name, own) in [("Stacks", &mut handler.stacks), ("Cosmetics", &mut handler.cosmetics)] {
                let Some(Tag::Compound(items)) = saved.get(&name.into()) else { continue };
                let mut read = Stacks::new(1);
                read.read(items);
                for (place, loaded) in own.now.iter_mut().take(size).zip(read.now) {
                    match place {
                        None => *place = loaded,
                        Some(_) => self.invalid.extend(loaded),
                    }
                }
            }
        }
    }

    /// Everything worn that counts, with the slot and its number.
    pub fn each(&self) -> impl Iterator<Item = (&Handler, usize, &ItemStack)> {
        self.handlers.iter().flat_map(|handler| {
            let stacks = handler.stacks.now.iter().enumerate();
            stacks.filter_map(move |(index, stack)| Some((handler, index, stack.as_ref()?)))
        })
    }
}

/// Kept with every entity that can wear something, saved with it, and kept when a player dies.
pub static WORN: AttachmentType<Arc<Worn>> = AttachmentType {
    namespace: crate::ID,
    name: "inventory",
    default: Default::default,
    codec: Some(AttachmentCodec {
        encode: |worn| Ok::<_, AttachmentError>(worn.write(false)),
        decode: |saved| Ok(Arc::new(Worn::read(saved))),
    }),
    copy_on_death: true,
    sync: false,
};

#[cfg(test)]
#[path = "inventory_tests.rs"]
mod tests;
