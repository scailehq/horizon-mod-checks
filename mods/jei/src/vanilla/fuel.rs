//! What burns: `AbstractFuelCategory` and `FuelRecipeMaker`.
use crate::api::*;
use crate::gui::colors::{self, GuiColor};
use mod_api::{ClientHost, DrawContext, Text};
use std::sync::Arc;

pub struct Page {
    ty: RecipeType<Fuel>,
    title: &'static str,
    icon: Option<Picture>,
    /// How much faster it burns there.
    divisor: i32,
    width: i32,
}

impl Page {
    pub fn all(host: &dyn ClientHost) -> [Self; 3] {
        let width = 18 + 20 + crate::text::width(host, &count(10_000_000 * 200));
        let page = |ty, block, title, divisor| Self { ty, title, icon: super::icon(host, block).map(|icon| Arc::new(OnFire(icon)) as Picture), divisor, width };
        [
            page(recipe_types::smelting_fuel(), "furnace", "gui.jei.category.smelting_fuel", 1),
            page(recipe_types::smoking_fuel(), "smoker", "gui.jei.category.smoking_fuel", 2),
            page(recipe_types::blasting_fuel(), "blast_furnace", "gui.jei.category.blasting_fuel", 2),
        ]
    }
}

/// `IconWithFlameOverlay`.
struct OnFire(Picture);
impl Drawable for OnFire {
    fn width(&self) -> i32 {
        16
    }
    fn height(&self) -> i32 {
        16
    }
    fn draw(&self, cx: &Context, draw: &mut dyn DrawContext, x: f32, y: f32, context: RenderContext) {
        self.0.draw(cx, draw, x, y, context);
        stretched(draw, "jei:icons/flame", [14.0; 2], [x + 8.0, y + 8.0, 7.0, 7.0]);
    }
}

/// `createSmeltCountText`: how many things it smelts.
fn count(burn_time: i32) -> Text {
    if burn_time == 200 {
        return super::words("gui.jei.category.fuel.smeltCount.single");
    }
    Text::translate("gui.jei.category.fuel.smeltCount", vec![Text::literal(number(burn_time as f32 / 200.0))])
}
/// `NumberFormat.getNumberInstance()` with two decimals at most, as English writes it.
fn number(number: f32) -> String {
    let text = format!("{:.2}", f64::from(number));
    let (whole, part) = text.split_once('.').unwrap_or((&text, ""));
    let mut out = String::new();
    for (at, digit) in whole.chars().enumerate() {
        if at > 0 && (whole.len() - at) % 3 == 0 {
            out.push(',');
        }
        out.push(digit);
    }
    let part = part.trim_end_matches('0');
    if part.is_empty() { out } else { format!("{out}.{part}") }
}

impl RecipeCategory for Page {
    type Recipe = Fuel;
    fn recipe_type(&self) -> RecipeType<Fuel> {
        self.ty.clone()
    }
    fn title(&self) -> Text {
        super::words(self.title)
    }
    fn width(&self) -> i32 {
        self.width
    }
    fn height(&self) -> i32 {
        34
    }
    fn icon(&self) -> Option<Picture> {
        self.icon.clone()
    }
    fn set_recipe(&self, _: &Context, builder: &mut LayoutBuilder, fuel: &Fuel, _: &FocusGroup) {
        builder.input(1, 17).standard_background().add_all(fuel.inputs.iter().cloned());
    }
    fn create_extras(&self, _: &Context, extras: &mut Extras, fuel: &Fuel, _: &FocusGroup) {
        extras.animated_flame(fuel.burn_time / self.divisor).position(1, 0);
        extras
            .text(vec![count(fuel.burn_time)], self.width - 20, 34)
            .align(HorizontalAlignment::Center)
            .align_vertical(VerticalAlignment::Center)
            .color(colors::get(GuiColor::FuelSmeltCount))
            .position(20, 0);
    }
}

/// Everything of the list that burns, the shortest first.
pub fn recipes(cx: &Context) -> Vec<Fuel> {
    let mut all: Vec<Fuel> = super::items(cx)
        .into_iter()
        .filter_map(|stack| Some(Fuel { burn_time: cx.host.item_burn_time(stack.item()).filter(|time| *time > 0)?, inputs: vec![stack] }))
        .collect();
    all.sort_by_key(|fuel| fuel.burn_time);
    all
}

#[cfg(test)]
mod tests {
    #[test]
    fn numbers_look_like_javas() {
        assert_eq!([0.5, 1.5, 100.0, 12_345.678, 1_000_000.0, 0.125, 0.25].map(super::number), ["0.5", "1.5", "100", "12,345.68", "1,000,000", "0.12", "0.25"]);
    }
}
