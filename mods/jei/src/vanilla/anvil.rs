//! The anvil's page: `AnvilRecipeCategory` and `AnvilRecipeMaker`.
use super::stacks;
use crate::api::*;
use crate::gui::colors::{self, GuiColor};
use mod_api::{ClientHost, EnchantmentInfo, Identifier, ItemStack, Text};

const SIZE: [i32; 2] = [125, 38];

pub struct Page {
    icon: Option<Picture>,
    known: Vec<EnchantmentInfo>,
}

impl Page {
    pub fn new(host: &dyn ClientHost) -> Self {
        Self { icon: super::icon(host, "anvil"), known: host.enchantments() }
    }
}

fn is_creative(host: &dyn ClientHost) -> bool {
    host.local_player().and_then(|player| player.is_creative(host)).unwrap_or(false)
}
/// `playerHasEnoughLevels`.
fn can_pay(host: &dyn ClientHost, cost: i32) -> bool {
    let Some(experience) = host.local_player().and_then(|player| player.experience(host)) else { return true };
    is_creative(host) || (cost < 40 && cost <= experience.level)
}

/// Things that belong together, one by one, stay together when one of them was looked up. The same
/// for the anvil and the grindstone.
pub fn link(builder: &mut LayoutBuilder, [left, right, output]: [(SlotId, usize); 3]) {
    if left.1 == right.1 {
        if left.1 == output.1 {
            builder.link(&[left.0, right.0, output.0]);
        }
    } else if left.1 == output.1 && right.1 == 1 {
        builder.link(&[left.0, output.0]);
    } else if right.1 == output.1 && left.1 == 1 {
        builder.link(&[right.0, output.0]);
    }
}

impl RecipeCategory for Page {
    type Recipe = Anvil;
    fn recipe_type(&self) -> RecipeType<Anvil> {
        recipe_types::anvil()
    }
    fn title(&self) -> Text {
        super::words("block.minecraft.anvil")
    }
    fn width(&self) -> i32 {
        SIZE[0]
    }
    fn height(&self) -> i32 {
        SIZE[1]
    }
    fn icon(&self) -> Option<Picture> {
        self.icon.clone()
    }
    fn set_recipe(&self, _: &Context, builder: &mut LayoutBuilder, anvil: &Anvil, _: &FocusGroup) {
        let left = builder.input(1, 1).add_all(anvil.left.iter().cloned()).standard_background().name("leftSlot").id();
        let right = builder.input(50, 1).add_all(anvil.right.iter().cloned()).standard_background().name("rightSlot").id();
        let output = builder.output(108, 1).standard_background().add_all(anvil.outputs.iter().cloned()).id();
        link(builder, [(left, anvil.left.len()), (right, anvil.right.len()), (output, anvil.outputs.len())]);
    }
    fn create_extras(&self, cx: &Context, extras: &mut Extras, _: &Anvil, _: &FocusGroup) {
        extras.plus_sign().position(27, 3);
        extras.arrow().position(76, 1);
        let shown = |name: &str| extras.slots().iter().find(|slot| slot.name() == Some(name))?.displayed_item(cx);
        let (Some(left), Some(right)) = (shown("leftSlot"), shown("rightSlot")) else { return };
        let (_, cost) = stacks::anvil(cx.host, &self.known, &left, &right, is_creative(cx.host));
        let color = if can_pay(cx.host, cost) { GuiColor::AnvilCost } else { GuiColor::AnvilCostError };
        extras
            .text(vec![Text::translate("container.repair.cost", vec![Text::literal(cost.to_string())])], SIZE[0] - 4, 10)
            .color(colors::get(color))
            .shadow(true)
            .align(HorizontalAlignment::Right)
            .position(2, 27);
    }
    fn identifier(&self, anvil: &Anvil) -> Option<Identifier> {
        anvil.uid.clone()
    }
    fn source_recipe_ids(&self, _: &Context, _: &Anvil) -> Vec<Identifier> {
        Vec::new()
    }
}

/// First every way to repair, then every book on everything that takes it.
pub fn recipes(cx: &Context) -> Vec<Anvil> {
    let mut all = repairs(cx.host);
    all.extend(books(cx));
    all
}

fn repairs(host: &dyn ClientHost) -> Vec<Anvil> {
    let mut out = Vec::new();
    for item in host.item_keys() {
        let stack = ItemStack::of(item);
        let max = stacks::max_damage(host, &stack);
        let id = item.id(host).to_string();
        let Ok(name) = Identifier::parse(&id) else { continue };
        let uid = |kind: &str| stacks::made_id(name.namespace(), &format!("/anvil.{kind}.{id}"));
        // `canStoreEnchantments`: everything has room for them, unless it was taken away.
        if stacks::is_damageable(host, &stack) && host.item_default_component(item, "minecraft:enchantments").is_some() {
            let worn = stacks::damaged(host, &stack, max * 3 / 4);
            let mut output = stacks::damaged(host, &worn, stacks::same_item_damage(host, &worn, &worn));
            stacks::raise_repair_cost(host, &mut output);
            out.push(Anvil { left: vec![worn.clone()], right: vec![worn], outputs: vec![output], uid: uid("self_repair") });
        }
        let materials = stacks::repair_items(host, &stack);
        if !materials.is_empty() {
            let broken = stacks::damaged(host, &stack, max);
            let mut output = stacks::damaged(host, &broken, max - max.min(max / 4));
            stacks::raise_repair_cost(host, &mut output);
            out.push(Anvil { left: vec![broken], right: materials.into_iter().map(ItemStack::of).collect(), outputs: vec![output], uid: uid("materials_repair") });
        }
    }
    out
}

fn books(cx: &Context) -> Vec<Anvil> {
    let host = cx.host;
    let Some(book) = crate::ingredients::item(host, "minecraft:enchanted_book").map(ItemStack::of) else { return Vec::new() };
    let known = host.enchantments();
    let creative = is_creative(host);
    let books: Vec<(&str, Vec<ItemStack>)> =
        known.iter().map(|info| (&*info.id, (1..=info.max_level as i32).map(|level| stacks::enchanted(host, &book, &info.id, level)).collect())).collect();
    let mut out = Vec::new();
    for stack in super::items(cx).into_iter().filter(|stack| stacks::is_enchantable(host, stack)) {
        for (_, books) in books.iter().filter(|(id, _)| stacks::supports(host, &stack, id)) {
            let outputs: Vec<_> = books.iter().filter_map(|book| stacks::anvil(host, &known, &stack, book, creative).0).collect();
            if !outputs.is_empty() {
                out.push(Anvil { left: vec![stack.clone()], right: books.clone(), outputs, uid: None });
            }
        }
    }
    out
}
