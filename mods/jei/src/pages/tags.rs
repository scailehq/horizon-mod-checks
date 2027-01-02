//! What is in each tag of items, blocks and fluids: `TagInfoRecipeCategory` and `TagInfoRecipeMaker`.
use crate::api::*;
use crate::gui::colors::{self, GuiColor};
use mod_api::text::TextStyle;
use mod_api::{FluidStack, Identifier, ItemStack, Text};
use std::collections::HashSet;

const WIDTH: i32 = 142;
const HEIGHT: i32 = 110;

/// `TagInfoRecipe`.
pub struct Tagged {
    /// The tag.
    pub tag: TagKey,
    /// What is in it.
    pub ingredients: Vec<TypedIngredient>,
}

/// The tags of one registry: `item`, `block` or `fluid`.
pub struct Page {
    registry: &'static str,
    has_title: bool,
    icon: Option<Picture>,
}

/// `TagRecipeUtil.getRecipeTypeUid`.
pub fn page_uid(registry: &str) -> Identifier {
    Identifier::parse(&format!("minecraft:tag_recipes/{registry}")).expect("the name of a registry")
}

impl Page {
    /// One for each registry whose things can be shown.
    pub fn all(cx: &Context) -> [Self; 3] {
        ["block", "fluid", "item"].map(|registry| Self { registry, has_title: cx.host.translate(&format!("gui.jei.category.tagInformation.{registry}")).is_some(), icon: crate::ingredients::item(cx.host, "minecraft:name_tag").map(ingredient_picture) })
    }

    /// A page for each tag with something in it.
    pub fn recipes(&self, cx: &Context) -> Vec<Tagged> {
        let tags = cx.host.tags();
        let all = cx.jei.ingredients();
        let (mut seen, mut found) = (HashSet::new(), Vec::new());
        let mut add = |of: Option<Vec<mod_api::TagKey>>, members: &dyn Fn(mod_api::TagKey) -> Vec<TypedIngredient>| {
            for tag in of.unwrap_or_default() {
                let Some(id) = crate::ingredients::tag_name(cx.host, tag).filter(|id| seen.insert(id.clone())) else { continue };
                if id.path() == "hidden_from_recipe_viewers" {
                    continue;
                }
                let good = |ingredient: &TypedIngredient| all.helper(&ingredient.ty()).is_some_and(|helper| !helper.is_hidden_by_tags(cx.host, ingredient));
                let ingredients: Vec<_> = members(tag).into_iter().filter_map(|ingredient| all.checked(cx.host, ingredient)).filter(good).collect();
                if !ingredients.is_empty() {
                    found.push(Tagged { tag: TagKey { registry: self.registry.into(), id }, ingredients });
                }
            }
        };
        match self.registry {
            "block" => {
                let item = |block| cx.host.block_item(block).map(|item| ItemStack::of(item).into());
                for block in cx.host.block_keys() {
                    add(tags.block_tags(block), &|tag| tags.blocks(tag).unwrap_or_default().into_iter().filter_map(item).collect());
                }
            }
            "fluid" => {
                for fluid in all.all(&IngredientType::fluid()).iter().filter_map(|ingredient| ingredient.fluid()?.key()) {
                    add(tags.fluid_tags(fluid), &|tag| tags.fluids(tag).unwrap_or_default().into_iter().map(|fluid| FluidStack::new(fluid, 1000).into()).collect());
                }
            }
            _ => {
                for item in cx.host.item_keys() {
                    add(tags.item_tags(item), &|tag| tags.items(tag).unwrap_or_default().into_iter().map(|item| ItemStack::of(item).into()).collect());
                }
            }
        }
        found
    }
}

fn capitalized(word: &str) -> String {
    let mut letters = word.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

impl RecipeCategory for Page {
    type Recipe = Tagged;
    fn recipe_type(&self) -> RecipeType<Tagged> {
        RecipeType::new(page_uid(self.registry))
    }
    fn title(&self) -> Text {
        if self.has_title {
            Text::translate(format!("gui.jei.category.tagInformation.{}", self.registry), vec![])
        } else {
            Text::translate("gui.jei.category.tagInformation", vec![Text::literal(capitalized(self.registry))])
        }
    }
    fn width(&self) -> i32 {
        WIDTH
    }
    fn height(&self) -> i32 {
        HEIGHT
    }
    fn icon(&self) -> Option<Picture> {
        self.icon.clone()
    }
    fn set_recipe(&self, _: &Context, builder: &mut LayoutBuilder, tagged: &Tagged, _: &FocusGroup) {
        builder.invisible(Role::Input).add_all(tagged.ingredients.iter().cloned());
        for ingredient in &tagged.ingredients {
            builder.slot(Role::RenderOnly).add(ingredient.clone());
        }
    }
    fn create_extras(&self, _: &Context, extras: &mut Extras, tagged: &Tagged, _: &FocusGroup) {
        let mut style = TextStyle::default();
        style.color = Some(format!("#{:06X}", colors::get(GuiColor::TagInformationIdentifier) & 0xFF_FFFF));
        let text = vec![tagged.tag.title(), Text::literal(tagged.tag.id.to_string()).with_style(style)];
        extras.text(text, WIDTH, 20).color(colors::get(GuiColor::TagInformation)).line_spacing(0).align_vertical(VerticalAlignment::Center).align(HorizontalAlignment::Center);
        let slots = extras.slots().iter().filter(|slot| slot.role() == Role::RenderOnly).map(|slot| slot.index).collect();
        extras.scroll_grid(slots, 7, 5).place_in(Rect::new(0, 0, WIDTH, HEIGHT), HorizontalAlignment::Center, VerticalAlignment::Bottom);
    }
    fn identifier(&self, tagged: &Tagged) -> Option<Identifier> {
        Identifier::parse(&format!("{}:/{}", tagged.tag.id.namespace(), tagged.tag.id.path())).ok()
    }
    fn source_recipe_ids(&self, _: &Context, _: &Tagged) -> Vec<Identifier> {
        Vec::new()
    }
}
