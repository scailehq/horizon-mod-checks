//! The grindstone's page: `GrindstoneRecipeCategory` and `GrindstoneRecipeMaker`.
use super::stacks;
use crate::api::*;
use crate::gui::colors::{self, GuiColor};
use mod_api::{ClientHost, EnchantmentInfo, Identifier, ItemStack, Text};

const SIZE: [i32; 2] = [73, 52];

pub struct Page {
    icon: Option<Picture>,
    known: Vec<EnchantmentInfo>,
}

impl Page {
    pub fn new(host: &dyn ClientHost) -> Self {
        Self { icon: super::icon(host, "grindstone"), known: host.enchantments() }
    }
}

impl RecipeCategory for Page {
    type Recipe = Grindstone;
    fn recipe_type(&self) -> RecipeType<Grindstone> {
        recipe_types::grindstone()
    }
    fn title(&self) -> Text {
        super::words("gui.jei.category.grindstone")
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
    fn set_recipe(&self, _: &Context, builder: &mut LayoutBuilder, recipe: &Grindstone, _: &FocusGroup) {
        let top = builder.input(1, 1).add_all(recipe.top.iter().cloned()).standard_background().name("topSlot").id();
        let bottom = builder.input(1, 24).add_or_empty(recipe.bottom.iter().cloned()).standard_background().name("bottomSlot").id();
        let output = builder.slot(Role::RenderOnly).position(52, 13).output_background().add_all(recipe.outputs.iter().cloned()).id();
        super::anvil::link(builder, [(top, recipe.top.len()), (bottom, recipe.bottom.len()), (output, recipe.outputs.len())]);
    }
    fn create_extras(&self, cx: &Context, extras: &mut Extras, recipe: &Grindstone, _: &FocusGroup) {
        extras.arrow().position(20, 12);
        let [least, most] = recipe.experience.unwrap_or_else(|| {
            let bottom = recipe.bottom.first().and_then(Option::as_ref);
            let least = stacks::least_experience(cx.host, &self.known, [recipe.top.first(), bottom]);
            [least, least * 2]
        });
        if most > 0 {
            let numbers = [least, most].map(|number| Text::literal(number.to_string()));
            extras
                .text(vec![Text::translate("gui.jei.category.grindstone.experience", numbers.into())], SIZE[0], 10)
                .color(colors::get(GuiColor::GrindstoneExperience))
                .shadow(true)
                .align(HorizontalAlignment::Right)
                .position(0, 43);
        }
    }
    fn identifier(&self, recipe: &Grindstone) -> Option<Identifier> {
        recipe.uid.clone()
    }
    fn source_recipe_ids(&self, _: &Context, _: &Grindstone) -> Vec<Identifier> {
        Vec::new()
    }
}

/// First everything that can be repaired, then every enchantment that can be taken off.
pub fn recipes(cx: &Context) -> Vec<Grindstone> {
    let host = cx.host;
    let known = host.enchantments();
    let mut out = Vec::new();
    for stack in super::items(cx).into_iter().filter(|stack| stacks::is_damageable(host, stack)) {
        let worn = stacks::damaged(host, &stack, stacks::max_damage(host, &stack) * 3 / 4);
        if let Some(output) = stacks::grindstone(host, &known, &worn, Some(&worn)) {
            let uid = stacks::made_id("minecraft", &format!("/grindstone.self_repair.{}", stacks::description_id(host, stack.item())));
            out.push(Grindstone { top: vec![worn.clone()], bottom: vec![Some(worn)], outputs: vec![output], experience: None, uid });
        }
    }
    let items: Vec<ItemStack> = host.item_keys().into_iter().map(ItemStack::of).filter(|stack| stacks::is_enchantable(host, stack)).collect();
    for info in known.iter().filter(|info| !info.curse) {
        let fits: Vec<&ItemStack> = items.iter().filter(|stack| host.enchantment_supports(&info.id, stack.item())).collect();
        let Ok(id) = Identifier::parse(&info.id) else { continue };
        for level in 1..=(info.max_level as i32).min(10) {
            let (top, outputs): (Vec<_>, Vec<_>) = fits
                .iter()
                .filter_map(|stack| {
                    let top = stacks::enchanted(host, stack, &info.id, level);
                    let output = stacks::grindstone(host, &known, &top, None)?;
                    Some((top, output))
                })
                .unzip();
            if !top.is_empty() {
                let uid = stacks::made_id("minecraft", &format!("/grindstone.disenchantment.{}.{}.{level}", id.namespace(), id.path()));
                out.push(Grindstone { bottom: vec![None; top.len()], top, outputs, experience: None, uid });
            }
        }
    }
    out
}
