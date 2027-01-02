//! Fluids: `FluidIngredientHelper` and `FluidTankRenderer`.
use super::subtypes::Subtypes;
use crate::api::*;
use mod_api::ClientHost;
use mod_api::{DrawContext, FluidStack, Identifier, ItemStack, Text};
use std::sync::Arc;

pub struct Fluids {
    subtypes: Arc<Subtypes>,
}

impl Fluids {
    pub fn new(subtypes: Arc<Subtypes>) -> Self {
        Self { subtypes }
    }
}

fn fluid(ingredient: &TypedIngredient) -> &FluidStack {
    ingredient.fluid().expect("the fluids' helper is only asked about fluids")
}

fn id(host: &dyn ClientHost, stack: &FluidStack) -> String {
    stack.key().map_or_else(|| "minecraft:empty".to_owned(), |key| key.id(host).to_string())
}

fn is_source(host: &dyn ClientHost, id: &str) -> bool {
    // A flowing fluid has the bucket of its source, and the bucket names the source.
    id != "minecraft:empty" && host.fluid_bucket(id).and_then(|bucket| host.bucket_fluid(bucket)).is_none_or(|source| source.id(host) == id)
}

/// `getContainedFluid`: what is in a bucket, or in another mod's own tank. Only that mod knows how much is
/// in it, and nothing here needs that, so it always counts as a bucket full.
pub fn contained(host: &dyn ClientHost, ingredient: &TypedIngredient) -> Option<FluidStack> {
    let stack = ingredient.item()?;
    let fluid = host.bucket_fluid(stack.item()).or_else(|| {
        crate::link::fluid_in(|| {
            mod_api::ItemResource::of(stack).tooltip(host, false, false);
        })
    })?;
    Some(FluidStack::new(fluid, 1000))
}

/// `FluidStackListFactory`: a bucket of every fluid that stands still.
pub fn list(host: &dyn ClientHost) -> Vec<TypedIngredient> {
    host.registry_entries("minecraft:fluid")
        .unwrap_or_default()
        .into_iter()
        .map(|id| id.to_string())
        .filter(|id| is_source(host, id))
        .filter_map(|id| Some(FluidStack::new(host.fluid_key(&id)?, 1000).into()))
        .collect()
}

impl IngredientHelper for Fluids {
    fn ingredient_type(&self) -> IngredientType {
        IngredientType::fluid()
    }
    fn display_name(&self, host: &dyn ClientHost, ingredient: &TypedIngredient) -> String {
        host.fluid_name(&id(host, fluid(ingredient)))
    }
    fn uid(&self, host: &dyn ClientHost, ingredient: &TypedIngredient, context: UidContext) -> Uid {
        let stack = fluid(ingredient);
        let Some(key) = stack.key() else { return Uid::Other("minecraft:empty".into()) };
        match self.subtypes.of_fluid(host, stack, context) {
            Some(data) => Uid::FluidWith(key, Arc::new(data)),
            None => Uid::Fluid(key),
        }
    }
    fn grouping_uid(&self, _: &dyn ClientHost, ingredient: &TypedIngredient) -> Uid {
        ingredient.base().unwrap_or_else(|| Uid::Other("minecraft:empty".into()))
    }
    fn has_subtypes(&self, _: &TypedIngredient) -> bool {
        // JEI's helper for fluids never says so, also when a mod gave a fluid versions.
        false
    }
    fn amount(&self, ingredient: &TypedIngredient) -> i64 {
        i64::from(fluid(ingredient).amount)
    }
    fn copy_with_amount(&self, ingredient: &TypedIngredient, amount: i64) -> TypedIngredient {
        fluid(ingredient).with_amount(amount.clamp(0, i64::from(i32::MAX)) as u32).into()
    }
    fn colors(&self, host: &dyn ClientHost, ingredient: &TypedIngredient) -> Vec<u32> {
        crate::color::of_fluid(host, fluid(ingredient))
    }
    fn identifier(&self, host: &dyn ClientHost, ingredient: &TypedIngredient) -> Identifier {
        Identifier::parse(&id(host, fluid(ingredient))).unwrap_or_else(|_| super::vanilla())
    }
    fn cheat_stack(&self, host: &dyn ClientHost, ingredient: &TypedIngredient) -> Option<ItemStack> {
        host.fluid_bucket(&id(host, fluid(ingredient))).map(ItemStack::of)
    }
    fn normalize(&self, ingredient: &TypedIngredient) -> TypedIngredient {
        self.copy_with_amount(ingredient, 1000)
    }
    fn is_valid(&self, host: &dyn ClientHost, ingredient: &TypedIngredient) -> bool {
        fluid(ingredient).amount > 0 && is_source(host, &id(host, fluid(ingredient)))
    }
    fn is_on_server(&self, _: &dyn ClientHost, ingredient: &TypedIngredient) -> bool {
        fluid(ingredient).key().is_some()
    }
    fn tags(&self, host: &dyn ClientHost, ingredient: &TypedIngredient) -> Vec<Identifier> {
        let tags = host.tags();
        fluid(ingredient).key().and_then(|key| tags.fluid_tags(key)).unwrap_or_default().into_iter().filter_map(|tag| super::tag_name(host, tag)).collect()
    }
    fn is_hidden_by_tags(&self, host: &dyn ClientHost, ingredient: &TypedIngredient) -> bool {
        host.fluid_in_tag(&id(host, fluid(ingredient)), HIDDEN_FROM_RECIPE_VIEWERS) == Some(true)
    }
    fn tag_equivalent(&self, host: &dyn ClientHost, ingredients: &[&TypedIngredient]) -> Option<TagKey> {
        let fluids: Vec<_> = ingredients.iter().filter_map(|ingredient| ingredient.fluid()?.key()).collect();
        super::same_tag(host, &fluids, |fluid| host.tags().fluid_tags(fluid), |tag| host.tags().fluids(tag)).map(TagKey::fluid)
    }
    /// As `FluidStack.fixedAmountCodec` writes it: the id, and the components when there are any.
    fn to_json(&self, host: &dyn ClientHost, ingredient: &TypedIngredient) -> Option<mod_api::serde_json::Value> {
        let stack = fluid(ingredient);
        let mut json = mod_api::serde_json::Map::new();
        json.insert("id".into(), id(host, stack).into());
        if let Some(components) = &stack.components {
            json.insert("components".into(), crate::snbt::to_json(&mod_api::Tag::Compound(components.as_nbt().clone())));
        }
        Some(json.into())
    }
    fn from_json(&self, host: &dyn ClientHost, value: &mod_api::serde_json::Value) -> Option<TypedIngredient> {
        let id = value.as_str().or_else(|| value.get("id")?.as_str())?;
        let key = host.fluid_key(id)?;
        let components = value.get("components").and_then(crate::snbt::from_json).and_then(|tag| match tag {
            mod_api::Tag::Compound(patch) => Some(mod_api::Components::from(patch)),
            _ => None,
        });
        Some(fluid_stack(key, 1000, components).into())
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Amount {
    Hidden,
    Shown,
    WithCapacity,
}

/// `TilingDirection`: from which corner a fluid's picture repeats.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum TilingDirection {
    /// From the left top corner.
    DownRight,
    /// From the right top corner.
    DownLeft,
    /// From the left bottom corner.
    #[default]
    UpRight,
    /// From the right bottom corner.
    UpLeft,
}

/// `FluidTankRenderer`: a fluid as in a tank that holds `capacity` millibuckets.
#[derive(Clone, Copy, Debug)]
pub struct FluidRenderer {
    capacity: u64,
    amount: Amount,
    size: [i32; 2],
    tiling: TilingDirection,
}

/// `getShift`: how far the first picture sticks out, so that the last one ends at the edge.
fn shift(room: i32) -> i32 {
    (16 - room % 16) % 16
}

impl FluidRenderer {
    /// As in the list: always full, and without its amount in the tooltip.
    pub(crate) fn list() -> Self {
        Self { capacity: 1000, amount: Amount::Hidden, size: [16, 16], tiling: TilingDirection::UpRight }
    }
    /// A tank of a recipe (`setFluidRenderer`).
    pub fn tank(capacity: u64, show_capacity: bool, width: i32, height: i32, tiling: TilingDirection) -> Self {
        let amount = if show_capacity { Amount::WithCapacity } else { Amount::Shown };
        Self { capacity: capacity.max(1), amount, size: [width.max(1), height.max(1)], tiling }
    }
    /// How high the fluid stands.
    fn level(&self, amount: u32) -> i32 {
        let height = self.size[1] as u64;
        (u64::from(amount) * height / self.capacity).clamp(1, height) as i32
    }
}

/// `NumberFormat.getIntegerInstance`: `12,345`.
fn grouped(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

impl IngredientRenderer for FluidRenderer {
    fn draw(&self, host: &dyn ClientHost, draw: &mut dyn DrawContext, ingredient: &TypedIngredient, x: f32, y: f32, _: RenderContext) {
        let Some(stack) = ingredient.fluid() else { return };
        if stack.amount == 0 {
            return;
        }
        let Some(look) = host.fluid_look(stack) else { return };
        let ([width, height], level) = (self.size, self.level(stack.amount));
        use TilingDirection::*;
        let dx = if matches!(self.tiling, DownLeft | UpLeft) { shift(width) } else { 0 };
        let dy = if matches!(self.tiling, UpRight | UpLeft) { shift(level) } else { 0 };
        let mut tiles = Vec::new();
        for ty in (0..level + dy).step_by(16) {
            for tx in (0..width + dx).step_by(16) {
                tiles.push(mod_api::GuiDraw::AtlasSprite { sprite: look.sprite.clone().into(), x: tx - dx, y: height - level + ty - dy, w: 16, h: 16, color: look.tint });
            }
        }
        at(draw, x, y, |draw| {
            let clipped = draw.push_clip([0.0, (height - level) as f32, width as f32, level as f32]);
            let _ = draw.gui_paint(&tiles);
            if clipped.is_ok() {
                let _ = draw.pop_clip();
            }
        });
    }
    fn tooltip(&self, host: &dyn ClientHost, tooltip: &mut TooltipBuilder, ingredient: &TypedIngredient, advanced: bool) {
        let Some(stack) = ingredient.fluid() else { return };
        let id = id(host, stack);
        if id == "minecraft:empty" {
            return;
        }
        // assumed: `FluidStack.getTooltipLines` gives the name and, with F3+H, the id and the
        // number of components.
        tooltip.add(Text::literal(host.fluid_name(&id)));
        if advanced {
            tooltip.add(colored(Text::literal(id), "dark_gray"));
            if let Some(components) = &stack.components {
                tooltip.add(colored(Text::translate("item.components", vec![Text::literal(components.as_nbt().len().to_string())]), "dark_gray"));
            }
        }
        let amount = Text::literal(grouped(u64::from(stack.amount)));
        match self.amount {
            Amount::Hidden => {}
            Amount::Shown => tooltip.add(colored(Text::translate("jei.tooltip.liquid.amount", vec![amount]), "gray")),
            Amount::WithCapacity => {
                let capacity = Text::literal(grouped(self.capacity));
                tooltip.add(colored(Text::translate("jei.tooltip.liquid.amount.with.capacity", vec![amount, capacity]), "gray"));
            }
        }
    }
    fn width(&self) -> i32 {
        self.size[0]
    }
    fn height(&self) -> i32 {
        self.size[1]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tank_shows_even_a_drop() {
        let tank = FluidRenderer::tank(10_000, true, 16, 58, TilingDirection::default());
        assert_eq!([tank.level(1), tank.level(5_000), tank.level(20_000)], [1, 29, 58]);
        assert_eq!([shift(16), shift(29), shift(1)], [0, 3, 15]);
        assert_eq!([grouped(1), grouped(1000), grouped(1_234_567)], ["1", "1,000", "1,234,567"]);
    }
}
