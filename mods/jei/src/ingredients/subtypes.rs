//! Which versions of an item count as another item: `ISubtypeManager`.
use super::component;
use crate::api::UidContext;
use crate::vanilla::fireworks;
use mod_api::Compound;
use mod_api::{ClientHost, FluidKey, FluidStack, ItemKey, ItemStack, Tag};
use std::collections::HashMap;
use std::sync::Arc;

/// `ISubtypeInterpreter`: the data that makes a stack another item, or none when it is the plain one.
pub type ItemSubtype = Arc<dyn Fn(&dyn ClientHost, &ItemStack, UidContext) -> Option<Tag> + Send + Sync>;
/// The same for a fluid.
pub type FluidSubtype = Arc<dyn Fn(&dyn ClientHost, &FluidStack, UidContext) -> Option<Tag> + Send + Sync>;

/// Every item and fluid that has versions.
#[derive(Default, Clone)]
pub struct Subtypes {
    items: HashMap<ItemKey, ItemSubtype>,
    fluids: HashMap<FluidKey, FluidSubtype>,
}

impl Subtypes {
    /// `registerSubtypeInterpreter`. The first mod to say something about an item is right.
    pub fn item(&mut self, item: ItemKey, interpreter: ItemSubtype) {
        if self.items.contains_key(&item) {
            crate::log::error(format_args!("An interpreter is already registered for this item: {item:?}"));
            return;
        }
        self.items.insert(item, interpreter);
    }
    /// `registerSubtypeInterpreter` for a fluid.
    pub fn fluid(&mut self, fluid: FluidKey, interpreter: FluidSubtype) {
        if self.fluids.contains_key(&fluid) {
            crate::log::error(format_args!("An interpreter is already registered for this fluid: {fluid:?}"));
            return;
        }
        self.fluids.insert(fluid, interpreter);
    }
    /// `registerFromDataComponentTypes`: any difference in these components makes another item.
    pub fn item_components(&mut self, item: ItemKey, components: &[&str]) {
        let ids: Vec<String> = components.iter().map(|id| (*id).to_owned()).collect();
        self.item(
            item,
            Arc::new(move |host, stack, _| {
                let mut found = Compound::new();
                for id in &ids {
                    if let Some(value) = component(host, stack, id) {
                        found.insert(id.as_str().into(), value);
                    }
                }
                (ids.len() > 1 || !found.is_empty()).then_some(Tag::Compound(found))
            }),
        );
    }
    /// `getSubtypeData`.
    pub fn of_item(&self, host: &dyn ClientHost, stack: &ItemStack, context: UidContext) -> Option<Tag> {
        self.items.get(&stack.item())?(host, stack, context)
    }
    /// `getSubtypeData` for a fluid.
    pub fn of_fluid(&self, host: &dyn ClientHost, stack: &FluidStack, context: UidContext) -> Option<Tag> {
        self.fluids.get(&stack.key()?)?(host, stack, context)
    }
    /// `hasSubtypes`.
    pub fn has_item(&self, item: ItemKey) -> bool {
        self.items.contains_key(&item)
    }
    /// `hasSubtypes` for a fluid.
    pub fn has_fluid(&self, fluid: FluidKey) -> bool {
        self.fluids.contains_key(&fluid)
    }

    /// Minecraft's own (`VanillaPlugin.registerItemSubtypes`).
    pub(crate) fn vanilla(&mut self, host: &dyn ClientHost) {
        let item = |id: &str| super::item(host, &format!("minecraft:{id}"));
        for id in ["tipped_arrow", "potion", "splash_potion", "lingering_potion"] {
            if let Some(item) = item(id) {
                self.item(item, Arc::new(|host, stack, _| potion(host, stack).map(|id| Tag::String(id.as_str().into()))));
            }
        }
        if let Some(book) = item("enchanted_book") {
            self.item(
                book,
                Arc::new(|_, stack, _| {
                    let levels = stack.stored_enchantments().into_iter().map(|(id, level)| (id.as_str().into(), Tag::Int(level as i32)));
                    Some(Tag::Compound(levels.collect()))
                }),
            );
        }
        if let Some(light) = item("light") {
            self.item(
                light,
                Arc::new(|host, stack, _| match component(host, stack, "minecraft:block_state")? {
                    Tag::Compound(state) => state.get(&"level".into()).cloned(),
                    _ => None,
                }),
            );
        }
        for (id, kind) in [("firework_rocket", fireworks::rocket_kind as fn(&dyn ClientHost, &ItemStack) -> Option<Tag>), ("firework_star", fireworks::star_kind)] {
            if let Some(item) = item(id) {
                self.item(item, Arc::new(move |host, stack, _| kind(host, stack)));
            }
        }
        for (id, components) in [
            ("painting", &["minecraft:painting/variant"] as &[&str]),
            ("goat_horn", &["minecraft:instrument"]),
            ("suspicious_stew", &["minecraft:suspicious_stew_effects"]),
            ("ominous_bottle", &["minecraft:ominous_bottle_amplifier"]),
            ("shield", &["minecraft:base_color", "minecraft:banner_patterns"]),
            ("decorated_pot", &["minecraft:pot_decorations"]),
        ] {
            if let Some(item) = item(id) {
                self.item_components(item, components);
            }
        }
    }
}

/// The potion in a stack: `minecraft:swiftness`.
pub fn potion(host: &dyn ClientHost, stack: &ItemStack) -> Option<String> {
    let id = match component(host, stack, "minecraft:potion_contents")? {
        Tag::String(id) => id.to_string_lossy(),
        Tag::Compound(contents) => match contents.get(&"potion".into())? {
            Tag::String(id) => id.to_string_lossy(),
            _ => return None,
        },
        _ => return None,
    };
    Some(if id.contains(':') { id } else { format!("minecraft:{id}") })
}
