//! The composter's page: `CompostableRecipeCategory` and `CompostingRecipeMaker`.
use crate::api::*;
use crate::gui::colors::{self, GuiColor};
use mod_api::{ClientHost, Identifier, Text};

const SIZE: [i32; 2] = [120, 18];

pub struct Page {
    icon: Option<Picture>,
}

impl Page {
    pub fn new(host: &dyn ClientHost) -> Self {
        Self { icon: super::icon(host, "composter") }
    }
}

impl RecipeCategory for Page {
    type Recipe = Compost;
    fn recipe_type(&self) -> RecipeType<Compost> {
        recipe_types::composting()
    }
    fn title(&self) -> Text {
        super::words("gui.jei.category.compostable")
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
    fn set_recipe(&self, _: &Context, builder: &mut LayoutBuilder, compost: &Compost, _: &FocusGroup) {
        builder.input(1, 1).standard_background().add_all(compost.inputs.iter().cloned());
    }
    fn create_extras(&self, _: &Context, extras: &mut Extras, compost: &Compost, _: &FocusGroup) {
        let chance = (compost.chance * 100.0).floor() as i32;
        extras
            .text(vec![Text::translate("gui.jei.category.compostable.chance", vec![Text::literal(chance.to_string())])], SIZE[0] - 24, SIZE[1])
            .align(HorizontalAlignment::Center)
            .align_vertical(VerticalAlignment::Center)
            .color(colors::get(GuiColor::CompostingChance))
            .position(24, 0);
    }
    fn identifier(&self, compost: &Compost) -> Option<Identifier> {
        Some(compost.uid.clone())
    }
    fn source_recipe_ids(&self, _: &Context, _: &Compost) -> Vec<Identifier> {
        Vec::new()
    }
}

/// Everything of the list that a composter takes, the least chance first.
pub fn recipes(cx: &Context) -> Vec<Compost> {
    let mut all: Vec<Compost> = super::items(cx)
        .into_iter()
        .filter_map(|stack| {
            let chance = cx.host.item_compost_chance(stack.item()).filter(|chance| *chance > 0.0)?;
            let id = Identifier::parse(&stack.item().id(cx.host).to_string()).ok()?;
            Some(Compost { chance, uid: Identifier::from_parts("jei", &format!("/{}", id.path())).ok()?, inputs: vec![stack] })
        })
        .collect();
    all.sort_by(|a, b| a.chance.total_cmp(&b.chance));
    all
}
