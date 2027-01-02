//! A tooltip that stays where it is and can be clicked: `PinnedTooltipRenderer`.
use super::colors::{self, GuiColor};
use super::tooltip::beside_mouse;
use crate::api::*;
use mod_api::DrawContext;

/// Around the contents.
const MARGIN: i32 = 4 + 2;

/// Where such a tooltip is.
pub struct Frame {
    anchor: [i32; 2],
    /// Where its contents went the first time.
    corner: Option<[i32; 2]>,
    area: Rect,
}

impl Frame {
    /// It opened with the mouse there.
    pub fn new(mouse: [f64; 2]) -> Self {
        Self { anchor: mouse.map(|at| at as i32), corner: None, area: Rect::default() }
    }
    /// Whether the mouse is on it.
    pub fn is_over(&self, mouse: [f64; 2]) -> bool {
        self.area.contains(mouse[0], mouse[1])
    }
    /// Draws it, with everything else behind a shade.
    pub fn draw(&mut self, cx: &Context, draw: &mut dyn DrawContext, tooltip: TooltipBuilder) {
        let [width, height] = draw.size();
        draw.fill([0.0, 0.0, width, height], colors::get(GuiColor::InteractiveTooltipDim));
        if !self.area.is_empty() {
            Scalable::new("jei:interactive_ingredient_tooltip_background").draw(draw, self.area);
        }
        let corner = &mut self.corner;
        let area = tooltip.show_at(cx, draw, self.anchor, |screen, mouse, size| *corner.get_or_insert_with(|| beside_mouse(screen, mouse, size)));
        self.area = area.map_or(Rect::default(), |area| area.expand(MARGIN));
    }
}
