//! Items: `ItemStackHelper` and `ItemStackRenderer`.
use super::subtypes::Subtypes;
use crate::api::*;
use mod_api::ClientHost;
use mod_api::{DrawContext, Identifier, ItemResource, ItemStack, Tag, Text, TooltipElement};
use std::sync::Arc;

pub struct Items {
    subtypes: Arc<Subtypes>,
}

impl Items {
    pub fn new(subtypes: Arc<Subtypes>) -> Self {
        Self { subtypes }
    }
    /// `StackHelper.getUidForStack`.
    pub fn uid(&self, host: &dyn ClientHost, stack: &ItemStack, context: UidContext) -> Uid {
        match self.subtypes.of_item(host, stack, context) {
            Some(data) => Uid::ItemWith(stack.item(), Arc::new(data)),
            None => Uid::Item(stack.item()),
        }
    }
}

fn stack(ingredient: &TypedIngredient) -> &ItemStack {
    ingredient.item().expect("the items' helper is only asked about items")
}

impl IngredientHelper for Items {
    fn ingredient_type(&self) -> IngredientType {
        IngredientType::item()
    }
    fn display_name(&self, host: &dyn ClientHost, ingredient: &TypedIngredient) -> String {
        host.hover_name(stack(ingredient))
    }
    fn uid(&self, host: &dyn ClientHost, ingredient: &TypedIngredient, context: UidContext) -> Uid {
        Items::uid(self, host, stack(ingredient), context)
    }
    fn grouping_uid(&self, _: &dyn ClientHost, ingredient: &TypedIngredient) -> Uid {
        Uid::Item(stack(ingredient).item())
    }
    fn has_subtypes(&self, ingredient: &TypedIngredient) -> bool {
        self.subtypes.has_item(stack(ingredient).item())
    }
    fn display_mod_id(&self, host: &dyn ClientHost, ingredient: &TypedIngredient) -> String {
        ItemResource::of(stack(ingredient)).creator_mod_id(host).unwrap_or_else(|| self.identifier(host, ingredient).namespace().to_owned())
    }
    fn amount(&self, ingredient: &TypedIngredient) -> i64 {
        i64::from(stack(ingredient).count())
    }
    fn copy_with_amount(&self, ingredient: &TypedIngredient, amount: i64) -> TypedIngredient {
        let mut copy = stack(ingredient).clone();
        let _ = copy.set_count(amount.clamp(1, i64::from(i32::MAX)) as u32);
        copy.into()
    }
    fn colors(&self, host: &dyn ClientHost, ingredient: &TypedIngredient) -> Vec<u32> {
        crate::color::of_item(host, stack(ingredient))
    }
    fn identifier(&self, host: &dyn ClientHost, ingredient: &TypedIngredient) -> Identifier {
        Identifier::parse(&stack(ingredient).item().id(host).to_string()).unwrap_or_else(|_| super::vanilla())
    }
    fn cheat_stack(&self, _: &dyn ClientHost, ingredient: &TypedIngredient) -> Option<ItemStack> {
        Some(stack(ingredient).clone())
    }
    fn normalize(&self, ingredient: &TypedIngredient) -> TypedIngredient {
        if stack(ingredient).count() == 1 { ingredient.clone() } else { self.copy_with_amount(ingredient, 1) }
    }
    fn is_valid(&self, host: &dyn ClientHost, ingredient: &TypedIngredient) -> bool {
        stack(ingredient).count() > 0 && stack(ingredient).item().id(host) != "minecraft:air"
    }
    fn tags(&self, host: &dyn ClientHost, ingredient: &TypedIngredient) -> Vec<Identifier> {
        let (tags, item) = (host.tags(), stack(ingredient).item());
        let mut found = tags.item_tags(item).unwrap_or_default();
        if crate::config::get().lookups.block_tags
            && let Some(block) = host.item_block(item)
        {
            found.extend(tags.block_tags(block).unwrap_or_default());
        }
        found.into_iter().filter_map(|tag| super::tag_name(host, tag)).collect()
    }
    fn is_hidden_by_tags(&self, host: &dyn ClientHost, ingredient: &TypedIngredient) -> bool {
        let Some(tag) = Identifier::parse(HIDDEN_FROM_RECIPE_VIEWERS).ok().and_then(|id| host.tags().key(&id)) else { return false };
        let item = stack(ingredient).item();
        if host.tags().is_in_tag(item, tag) == Some(true) {
            return true;
        }
        crate::config::get().lookups.block_tags && host.item_block(item).is_some_and(|block| host.block_in_tag(block, HIDDEN_FROM_RECIPE_VIEWERS) == Some(true))
    }
    fn error_info(&self, host: &dyn ClientHost, ingredient: &TypedIngredient) -> String {
        host.item_to_snbt(stack(ingredient)).unwrap_or_else(|| stack(ingredient).item().id(host).to_string())
    }
    fn tag_equivalent(&self, host: &dyn ClientHost, ingredients: &[&TypedIngredient]) -> Option<TagKey> {
        let items: Vec<_> = ingredients.iter().filter_map(|ingredient| ingredient.item().map(ItemStack::item)).collect();
        super::same_tag(host, &items, |item| host.tags().item_tags(item), |tag| host.tags().items(tag)).map(TagKey::item)
    }
    /// `{"id": "minecraft:potion", "components": "{...}"}`: the components as one text, as JEI does.
    fn to_json(&self, host: &dyn ClientHost, ingredient: &TypedIngredient) -> Option<mod_api::serde_json::Value> {
        let stack = stack(ingredient);
        let mut json = mod_api::serde_json::Map::new();
        json.insert("id".into(), stack.item().id(host).to_string().into());
        if let Some(components) = stack.to_saved_nbt(host).and_then(|mut saved| saved.remove(&"components".into()))
            && !matches!(&components, Tag::Compound(patch) if patch.is_empty())
        {
            json.insert("components".into(), crate::snbt::write(&components).into());
        }
        Some(json.into())
    }
    fn from_json(&self, host: &dyn ClientHost, value: &mod_api::serde_json::Value) -> Option<TypedIngredient> {
        let id = value.get("id")?.as_str()?;
        let stack = match value.get("components") {
            None => ItemStack::of(super::item(host, id)?),
            Some(mod_api::serde_json::Value::String(components)) => host.item_from_snbt(&format!("{{id:\"{id}\",count:1,components:{components}}}"))?,
            Some(components) => host.item_from_json(&mod_api::serde_json::json!({"id": id, "count": 1, "components": components}).to_string()).ok()??,
        };
        Some(stack.into())
    }
}

pub struct Renderer;

impl IngredientRenderer for Renderer {
    fn draw(&self, _: &dyn ClientHost, draw: &mut dyn DrawContext, ingredient: &TypedIngredient, x: f32, y: f32, context: RenderContext) {
        let Some(stack) = ingredient.item() else { return };
        match context {
            RenderContext::Icon => {
                draw.item_stack(stack, [x, y], 16.0);
            }
            RenderContext::Ingredient => draw.gui_draw_item_with(stack, [x, y], None),
        }
    }
    fn tooltip(&self, host: &dyn ClientHost, tooltip: &mut TooltipBuilder, ingredient: &TypedIngredient, advanced: bool) {
        let Some(stack) = ingredient.item() else { return };
        // JEI always asks with the creative flag, so that hidden notes are shown.
        let words = || ItemResource::of(stack).tooltip(host, advanced, true);
        let elements = if tooltip.for_search { words() } else { crate::link::whole_tooltip(advanced, true, words) };
        match elements {
            Some(elements) => tooltip.lines.extend(elements.into_iter().map(|element| match element {
                TooltipElement::Text(text, u32::MAX) => TooltipLine::Text(text),
                TooltipElement::Text(text, rgba) => {
                    // Packed as `rgba` packs it: red in the lowest byte.
                    let [r, g, b, _] = rgba.to_le_bytes();
                    let own = text.style.color.is_some();
                    TooltipLine::Text(if own { text } else { colored(text, &format!("#{r:02X}{g:02X}{b:02X}")) })
                }
                TooltipElement::Image(image) => TooltipLine::Component(Arc::new(crate::gui::tooltip::ItemImage(image))),
            })),
            None => tooltip.add(Text::literal(host.hover_name(stack))),
        }
    }
}
