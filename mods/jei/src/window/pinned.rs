//! The tooltip of a slot that stays while the key is held, with everything the slot can be:
//! `InteractiveIngredientTooltip` and `PinnedTooltipRenderer`.
use super::Spot;
use crate::api::*;
use crate::gui::grid_tooltip::IngredientGrid;
use crate::gui::pinned::Frame;
use mod_api::{CursorShape, DrawContext};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

/// A grid of slots that can be clicked.
struct LiveGrid {
    grid: IngredientGrid,
    slots: Mutex<HashMap<usize, RecipeSlot>>,
}

impl TooltipComponent for LiveGrid {
    fn size(&self, cx: &Context) -> [i32; 2] {
        self.grid.size(cx)
    }
    fn draw(&self, cx: &Context, draw: &mut dyn DrawContext, x: f32, y: f32) {
        let mut slots = self.slots.lock().unwrap_or_else(PoisonError::into_inner);
        self.grid.draw_with(cx, draw, x as i32, y as i32, |draw, i, ingredient, [x, y], hovered| {
            let slot = slots.entry(i).or_insert_with(|| {
                cx.jei.recipes().slot(cx, Role::Output, 0, |slot| {
                    slot.add_all([ingredient.clone()]);
                })
            });
            slot.set_position(x, y);
            slot.draw(cx, draw, hovered);
        });
    }
}

/// Such a tooltip.
pub struct Pinned {
    /// The slot it is about.
    pub source: Spot,
    grid: Arc<LiveGrid>,
    frame: Frame,
}

impl Pinned {
    /// `create`: None when there is nothing to choose from.
    pub fn new(source: Spot, all: Vec<TypedIngredient>, mouse: [f64; 2]) -> Option<Self> {
        let grid = LiveGrid { slots: Mutex::default(), grid: IngredientGrid::new(all.clone()) };
        (all.len() > 1).then(|| Self { source, grid: Arc::new(grid), frame: Frame::new(mouse) })
    }
    /// Its grid.
    pub fn grid(&self) -> &IngredientGrid {
        &self.grid.grid
    }
    /// Whether the mouse is on it.
    pub fn is_over(&self, mouse: [f64; 2]) -> bool {
        self.frame.is_over(mouse)
    }
    /// Draws it over everything. `tooltip` is that of the slot, and `usual` the grid in there.
    pub fn draw(&mut self, cx: &Context, draw: &mut dyn DrawContext, mouse: [f64; 2], mut tooltip: TooltipBuilder, usual: Option<Arc<IngredientGrid>>) {
        let own = || TooltipLine::Component(self.grid.clone());
        let is_usual = |line: &TooltipLine| matches!((line, &usual), (TooltipLine::Component(one), Some(usual)) if std::ptr::addr_eq(Arc::as_ptr(one), Arc::as_ptr(usual)));
        match tooltip.lines.iter().position(is_usual) {
            Some(at) => tooltip.lines[at] = own(),
            None => tooltip.lines.push(own()),
        }
        self.grid().set_mouse(mouse);
        self.frame.draw(cx, draw, tooltip);
        let grid = &self.grid.grid;
        let under = grid.ingredient_under(mouse).map(|(_, ingredient)| ingredient);
        if self.is_over(mouse) {
            draw.request_cursor(if grid.is_dragging() {
                CursorShape::ResizeNs
            } else if under.is_some() || grid.is_over_bar(mouse) {
                CursorShape::PointingHand
            } else {
                CursorShape::Arrow
            });
        }
        if let Some(ingredient) = under
            && let Some(renderer) = cx.jei.ingredients().renderer(&ingredient.ty())
        {
            let mut tooltip = TooltipBuilder::new();
            cx.jei.ingredients().tooltip_with(cx.host, &mut tooltip, &*renderer, ingredient);
            tooltip.show(cx, mouse.map(|at| at as i32));
        }
    }
}
