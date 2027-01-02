// The pictures in an item's own tooltip, drawn by the game: `crate::game::stations::fnr_jei_images`. It is what
// `Game::draw_tooltip_image` does, which only Horizon's own tooltips can call.
use ::horizon_client::text::Text;
use ::mod_api::TooltipImageSource;

use super::{Game, HudBatch};
use super::tooltip::Element;
use crate::game::api_values::TryIntoApi;
use ::horizon_client::items::ItemStack;
use ::mod_api::{TooltipElement, TooltipImage};

/// An item's tooltip with everything in it, as `Game::draw_stack_tooltip` puts it together. Only when JEI is
/// about to show one, or wants to know what fluid is in the item: what a mod can ask the game for has the words alone.
pub fn whole(game: &Game, stack: &ItemStack) {
    if ::mod_jei::link::take_asked_fluid() {
        let mut fluid = None;
        if let Ok(stack) = stack.try_into_api() {
            game.native_contained_fluid(&stack, &mut fluid);
        }
        ::mod_jei::link::answer_fluid(fluid);
    }
    if let Some((advanced, creative)) = ::mod_jei::link::take_asked_tooltip()
        && let Some(elements) = gather(game, stack, advanced, creative)
    {
        ::mod_jei::link::answer_tooltip(elements);
    }
}

fn gather(game: &Game, stack: &ItemStack, advanced: bool, creative: bool) -> Option<Vec<TooltipElement>> {
    let lines = game.build_stack_tooltip_lines(stack, false, creative, advanced, true);
    let mut size = None;
    game.native_tooltip_component(stack, &mut size);
    let images = size.filter(|size| size.iter().all(|side| side.is_finite() && *side > 0.0)).and_then(|size| {
        Some(TooltipImage { source: TooltipImageSource::ItemPart(stack.try_into_api().ok()?), size })
    });
    let elements = game.gather_tooltip_components(stack, lines, images.into_iter().collect(), game.gui_size())?;
    elements
        .into_iter()
        .map(|element| match element {
            Element::Text(text, color) => Some(TooltipElement::Text(text.try_into_api().ok()?, color)),
            Element::Image(image) => Some(TooltipElement::Image(image)),
        })
        .collect()
}

/// Everything JEI asked for in this frame. Its tooltip is the last thing on a screen, so they may come after it.
pub fn draw(game: &mut Game, batch: &mut HudBatch) {
    for (image, origin, size) in ::mod_jei::link::take_images() {
        match &image.source {
            TooltipImageSource::ItemPart(stack) => {
                let Ok(stack) = crate::game::api_values::stack_value(stack) else { continue };
                game.native_tooltip_component_draw(&stack, batch, origin, size);
            }
            TooltipImageSource::Bundle(stack) => {
                let Ok(stack) = crate::game::api_values::stack_value(stack) else { continue };
                let lines = game.gui.atlas.font.split_lines(&Text::translate("item.minecraft.bundle.empty.description", &[]), 96.0).len();
                if let Some(layout) = ::horizon_client::item_tooltip::bundle_tooltip(game.items(), &stack, origin[0], origin[1], size[0], lines) {
                    game.draw_bundle_tooltip(batch, &layout);
                    game.draw_bundle_selected_name(batch, &layout, origin[0], origin[1], size[0]);
                }
            }
        }
    }
}
