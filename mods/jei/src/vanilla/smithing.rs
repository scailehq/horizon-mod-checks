//! The smithing table's page: `SmithingRecipeCategory` and its two extensions.
use super::{displays, stacks};
use crate::api::*;
use crate::ingredients::{component, stacks_of};
use mod_api::{ClientHost, Identifier, ItemStack, RecipeRule, RecipeTrimPattern, Tag, Text};

pub struct Page {
    icon: Option<Picture>,
}

impl Page {
    pub fn new(host: &dyn ClientHost) -> Self {
        Self { icon: super::icon(host, "smithing_table") }
    }
}

impl RecipeCategory for Page {
    type Recipe = GameRecipe;
    fn recipe_type(&self) -> RecipeType<GameRecipe> {
        recipe_types::smithing()
    }
    fn title(&self) -> Text {
        super::words("block.minecraft.smithing_table")
    }
    fn width(&self) -> i32 {
        108
    }
    fn height(&self) -> i32 {
        28
    }
    fn icon(&self) -> Option<Picture> {
        self.icon.clone()
    }
    fn set_recipe(&self, cx: &Context, builder: &mut LayoutBuilder, recipe: &GameRecipe, _: &FocusGroup) {
        let Some(extension) = cx.jei.extensions().smithing(recipe) else { return };
        extension.set_template(cx, recipe, builder.input(1, 6).standard_background());
        extension.set_base(cx, recipe, builder.input(19, 6).standard_background());
        extension.set_addition(cx, recipe, builder.input(37, 6).standard_background());
        extension.set_output(cx, recipe, builder.output(91, 6).standard_background());
    }
    fn create_extras(&self, _: &Context, extras: &mut Extras, _: &GameRecipe, _: &FocusGroup) {
        extras.arrow().position(61, 6);
    }
    fn on_displayed_update(&self, cx: &Context, recipe: &GameRecipe, slots: &mut [RecipeSlot], focuses: &FocusGroup) {
        if let Some(extension) = cx.jei.extensions().smithing(recipe) {
            extension.on_displayed_update(cx, recipe, slots, focuses);
        }
    }
    fn identifier(&self, recipe: &GameRecipe) -> Option<Identifier> {
        Some(recipe.id.clone())
    }
    fn source_recipe_ids(&self, cx: &Context, recipe: &GameRecipe) -> Vec<Identifier> {
        cx.jei.extensions().smithing(recipe).and_then(|extension| extension.source_recipe_ids(recipe)).unwrap_or_else(|| recipe.sources())
    }
    fn equality_id(&self, recipe: &GameRecipe) -> Option<Identifier> {
        Some(recipe.id.clone())
    }
    fn to_json(&self, _: &Context, recipe: &GameRecipe) -> Option<mod_api::serde_json::Value> {
        Some(super::to_json(recipe))
    }
    fn from_json(&self, cx: &Context, value: &mod_api::serde_json::Value) -> Option<GameRecipe> {
        super::from_json(cx, &self.recipe_type(), value)
    }
}

/// What goes in a slot, from the recipe's file.
fn part(cx: &Context, recipe: &GameRecipe, name: &str) -> Option<SlotDisplay> {
    Some(displays::ingredient(cx.host, recipe.recipe()?.json.get(name)?))
}
fn set(cx: &Context, recipe: &GameRecipe, name: &str, slot: &mut SlotBuilder) {
    if let Some(display) = part(cx, recipe, name) {
        slot.add(display);
    }
}
/// `SmithingCategoryExtension.setOutput`: what is made of each template and each thing, with the
/// first addition.
fn set_output(cx: &Context, recipe: &GameRecipe, slot: &mut SlotBuilder) {
    let all = |name| part(cx, recipe, name).map(|display| stacks_of(cx, &display)).unwrap_or_default();
    let (templates, bases) = (all("template").len().max(1), all("base"));
    let addition = all("addition").into_iter().next();
    for _ in 0..templates {
        slot.add_or_empty(bases.iter().map(|base| assemble(cx.host, recipe, base, addition.as_ref())));
        if bases.is_empty() {
            slot.add_or_empty([None::<ItemStack>]);
        }
    }
}

/// `SmithingRecipe.assemble`. The template itself doesn't matter for what is made.
fn assemble(host: &dyn ClientHost, recipe: &GameRecipe, base: &ItemStack, addition: Option<&ItemStack>) -> Option<ItemStack> {
    match recipe.recipe()?.rule.as_ref()? {
        RecipeRule::SmithingTransform { result, .. } => stacks::transmute(host, result, base),
        RecipeRule::SmithingTrim { pattern, .. } => {
            let material = component(host, addition?, "minecraft:provides_trim_material")?;
            let pattern = match pattern {
                RecipeTrimPattern::Reference(id) => Tag::String(id.as_str().into()),
                RecipeTrimPattern::Inline { asset_id, description, decal } => {
                    Tag::compound([("asset_id", Tag::String(asset_id.as_str().into())), ("description", description.clone()), ("decal", Tag::Byte((*decal).into()))])
                }
                _ => return None,
            };
            let trim = Tag::compound([("material", material), ("pattern", pattern)]);
            if component(host, base, "minecraft:trim").as_ref() == Some(&trim) {
                return None;
            }
            let mut made = base.clone();
            made.set_count(1).ok()?;
            stacks::set(host, &mut made, "minecraft:trim", trim);
            Some(made)
        }
        _ => None,
    }
}

/// `SmithingTransformCategoryExtension`: one thing becomes another.
pub struct Transform;
/// `SmithingTrimCategoryExtension`: armour gets a pattern.
pub struct Trim;

macro_rules! parts {
    () => {
        fn set_template(&self, cx: &Context, recipe: &GameRecipe, slot: &mut SlotBuilder) {
            set(cx, recipe, "template", slot);
        }
        fn set_base(&self, cx: &Context, recipe: &GameRecipe, slot: &mut SlotBuilder) {
            set(cx, recipe, "base", slot);
        }
        fn set_addition(&self, cx: &Context, recipe: &GameRecipe, slot: &mut SlotBuilder) {
            set(cx, recipe, "addition", slot);
        }
        fn set_output(&self, cx: &Context, recipe: &GameRecipe, slot: &mut SlotBuilder) {
            set_output(cx, recipe, slot);
        }
    };
}

impl SmithingExtension for Transform {
    parts!();
}
impl SmithingExtension for Trim {
    parts!();
    fn on_displayed_update(&self, cx: &Context, recipe: &GameRecipe, slots: &mut [RecipeSlot], focuses: &FocusGroup) {
        let [_, base, addition, output] = slots else { return };
        let addition = addition.displayed_item(cx);
        let base = if focuses.of(Role::Output).next().is_none() {
            base.displayed_item(cx)
        } else {
            // The armour that was looked up, without its pattern.
            let plain = output.displayed_item(cx).map(|stack| ItemStack::of(stack.item()));
            base.show_instead(cx, |slot| {
                slot.add_or_empty([plain.clone()]);
            });
            plain
        };
        let made = base.and_then(|base| assemble(cx.host, recipe, &base, addition.as_ref()));
        output.show_instead(cx, |slot| {
            slot.add_or_empty([made]);
        });
    }
}
