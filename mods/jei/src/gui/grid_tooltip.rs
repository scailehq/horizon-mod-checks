//! Pictures in tooltips: everything a slot can hold, and what a recipe needs in all.
//! `IngredientGridTooltipComponent`, `TagContentTooltipComponent`, `IngredientsTooltipComponent`,
//! `IngredientTooltipComponent` and `RecipeSlotOptionsTooltipComponent`.
use super::scroll::{self, Amount, Scrollbar};
use super::clipped;
use crate::api::*;
use crate::text;
use mod_api::{DrawContext, Text};
use std::sync::Mutex;

const CELL: i32 = 18;
const PADDING: i32 = 3;
const GRID_PADDING: i32 = 1;
const BOTTOM: i32 = 2;
const GAP: i32 = 2;
const COLUMNS: i32 = 10;
const ROWS: i32 = 4;

/// The widest a grid gets: other lines are wrapped to it.
pub const WIDEST: i32 = 2 * PADDING + 2 * GRID_PADDING + COLUMNS * CELL + GAP + scroll::WIDTH;

#[derive(Default)]
struct GridState {
    bar: Scrollbar,
    area: Rect,
    offset: f32,
    mouse: Option<[f64; 2]>,
}

/// A grid of ingredients that scrolls.
pub struct IngredientGrid {
    all: Vec<TypedIngredient>,
    columns: i32,
    rows: i32,
    hidden: i32,
    state: Mutex<GridState>,
}

impl IngredientGrid {
    /// A grid with these.
    pub fn new(all: Vec<TypedIngredient>) -> Self {
        let count = all.len() as i32;
        let columns = count.min(COLUMNS);
        let rows = scroll::total_rows(count, columns).min(ROWS);
        Self { hidden: scroll::hidden_rows(count, columns, rows), all, columns, rows, state: Mutex::default() }
    }
    fn state(&self) -> std::sync::MutexGuard<'_, GridState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn amount(&self) -> Amount {
        let by = if scroll::smooth() { CELL } else { 1 };
        Amount { visible: self.rows * by, hidden: self.hidden * by }
    }
    /// Where the mouse is, so that the one under it can be found.
    pub fn set_mouse(&self, mouse: [f64; 2]) {
        self.state().mouse = Some(mouse);
    }
    /// Whether the mouse is on the scroll bar.
    pub fn is_over_bar(&self, mouse: [f64; 2]) -> bool {
        self.state().bar.area.contains(mouse[0], mouse[1])
    }
    /// Whether the player holds the scroll bar.
    pub fn is_dragging(&self) -> bool {
        self.state().bar.is_dragging()
    }
    /// The wheel. False when nothing moved.
    pub fn scroll(&self, turn: f64) -> bool {
        if turn == 0.0 || self.hidden == 0 {
            return false;
        }
        let mut state = self.state();
        let offset = (state.offset - scroll::wheel(self.hidden, CELL, turn)).clamp(0.0, 1.0);
        let moved = offset != state.offset;
        state.offset = offset;
        moved
    }
    /// A press. True when it was on the scroll bar.
    pub fn press(&self, mouse: [f64; 2]) -> bool {
        let mut state = self.state();
        let Some(offset) = state.bar.clone().start(mouse, self.amount(), state.offset) else { return false };
        let old = state.offset;
        state.bar.start(mouse, self.amount(), old);
        state.offset = offset;
        true
    }
    /// The held mouse moved.
    pub fn drag(&self, mouse_y: f64) -> bool {
        let mut state = self.state();
        let Some(offset) = state.bar.drag(mouse_y, self.amount(), state.offset) else { return false };
        state.offset = offset;
        true
    }
    /// The mouse was let go.
    pub fn release(&self) {
        self.state().bar.stop();
    }
    fn under(&self, state: &GridState, mouse: [f64; 2]) -> Option<usize> {
        if state.area.is_empty() {
            return None;
        }
        let (x, y) = (mouse[0] as i32 - state.area.x - GRID_PADDING, mouse[1] as i32 - state.area.y - GRID_PADDING);
        if x < 0 || y < 0 || x / CELL >= self.columns || y >= self.rows * CELL {
            return None;
        }
        let row = (y + scroll::scrolled(self.hidden, CELL, state.offset)) / CELL;
        let index = (row * self.columns + x / CELL) as usize;
        (index < self.all.len()).then_some(index)
    }
    /// The one under the mouse, and its number.
    pub fn ingredient_under(&self, mouse: [f64; 2]) -> Option<(usize, &TypedIngredient)> {
        let index = self.under(&self.state(), mouse)?;
        Some((index, &self.all[index]))
    }
    /// Draws it. `each` draws one more thing for every ingredient: its number, its place, and whether the
    /// mouse is on it.
    pub fn draw_with(&self, cx: &Context, draw: &mut dyn DrawContext, x: i32, y: i32, mut each: impl FnMut(&mut dyn DrawContext, usize, &TypedIngredient, [i32; 2], bool)) {
        let [w, h] = self.size(cx);
        Scalable::new("jei:recipe_preview_background_v2").draw(draw, Rect::new(x, y, w, h));
        let mut state = self.state();
        state.area = Rect::new(x + PADDING, y + PADDING, w - 2 * PADDING, h - 2 * PADDING - BOTTOM);
        let (grid_x, grid_y) = (state.area.x + GRID_PADDING, state.area.y + GRID_PADDING);
        let scrolled = scroll::scrolled(self.hidden, CELL, state.offset);
        let (first, part) = (scrolled / CELL, scrolled % CELL);
        let hovered = state.mouse.and_then(|mouse| self.under(&state, mouse));
        let from = (first * self.columns) as usize;
        let to = (from + ((self.rows + i32::from(part > 0)) * self.columns) as usize).min(self.all.len());
        let slot = pictures::slot();
        let mut cells = |draw: &mut dyn DrawContext| {
            for i in from..to {
                let (column, row) = (i as i32 % self.columns, i as i32 / self.columns - first);
                let at = [grid_x + column * CELL, grid_y + row * CELL - part];
                slot.draw(cx, draw, at[0] as f32, at[1] as f32, RenderContext::Ingredient);
                each(draw, i, &self.all[i], [at[0] + 1, at[1] + 1], hovered == Some(i));
            }
        };
        if part > 0 {
            clipped(draw, Rect::new(grid_x, grid_y, self.columns * CELL, self.rows * CELL), cells);
        } else {
            cells(draw);
        }
        if self.hidden > 0 {
            state.bar.area = Rect::new(grid_x + self.columns * CELL + GAP, grid_y, scroll::WIDTH, self.rows * CELL);
            state.bar.draw(draw, self.amount(), state.offset);
        }
    }
}

impl TooltipComponent for IngredientGrid {
    fn size(&self, _: &Context) -> [i32; 2] {
        let bar = if self.hidden > 0 { GAP + scroll::WIDTH } else { 0 };
        [2 * PADDING + 2 * GRID_PADDING + self.columns * CELL + bar, 2 * PADDING + 2 * GRID_PADDING + self.rows * CELL + BOTTOM]
    }
    fn draw(&self, cx: &Context, draw: &mut dyn DrawContext, x: f32, y: f32) {
        self.draw_with(cx, draw, x as i32, y as i32, |draw, _, ingredient, [x, y], _| {
            cx.jei.ingredients().draw(cx.host, draw, ingredient, x as f32, y as f32, RenderContext::Ingredient);
        });
    }
}

/// What a recipe needs in all, the most of it first.
pub struct IngredientSummary(Vec<TypedIngredient>);

impl IngredientSummary {
    const PER_ROW: i32 = 16;

    /// Adds up what is shown in the slots of a recipe.
    pub fn new(cx: &Context, shown: impl IntoIterator<Item = TypedIngredient>) -> Self {
        // assumed: what there is equally much of stays in the order of the recipe. In Java that order is
        // that of a `HashMap` by the hashes of the ingredients, so it can be any.
        let mut sums: Vec<(Uid, i64, TypedIngredient)> = Vec::new();
        for ingredient in shown {
            let Some(helper) = cx.jei.ingredients().helper(&ingredient.ty()) else { continue };
            let amount = helper.amount(&ingredient);
            if amount == -1 {
                continue;
            }
            let uid = helper.uid(cx.host, &ingredient, UidContext::Recipe);
            match sums.iter_mut().find(|sum| sum.0 == uid) {
                Some(sum) => sum.1 += amount,
                None => sums.push((uid, amount, ingredient)),
            }
        }
        sums.sort_by_key(|sum| std::cmp::Reverse(sum.1));
        Self(sums.into_iter().filter_map(|(_, amount, ingredient)| Some(cx.jei.ingredients().helper(&ingredient.ty())?.copy_with_amount(&ingredient, amount))).collect())
    }
}

impl TooltipComponent for IngredientSummary {
    fn size(&self, _: &Context) -> [i32; 2] {
        let count = self.0.len() as i32;
        [CELL * count.min(Self::PER_ROW), 4 + CELL * scroll::total_rows(count, Self::PER_ROW)]
    }
    fn draw(&self, cx: &Context, draw: &mut dyn DrawContext, x: f32, y: f32) {
        for (i, ingredient) in self.0.iter().enumerate() {
            let i = i as i32;
            let at = [(1 + i % Self::PER_ROW * CELL) as f32, (1 + i / Self::PER_ROW * CELL) as f32];
            cx.jei.ingredients().draw(cx.host, draw, ingredient, x + at[0], y + at[1], RenderContext::Ingredient);
        }
    }
}

/// One ingredient as a picture in a tooltip.
pub struct IngredientInTooltip(pub TypedIngredient);

impl TooltipComponent for IngredientInTooltip {
    fn size(&self, cx: &Context) -> [i32; 2] {
        cx.jei.ingredients().renderer(&self.0.ty()).map_or([0, 0], |renderer| [renderer.width() + 2, renderer.height() + 2])
    }
    fn draw(&self, cx: &Context, draw: &mut dyn DrawContext, x: f32, y: f32) {
        cx.jei.ingredients().draw(cx.host, draw, &self.0, x + 1.0, y + 1.0, RenderContext::Ingredient);
    }
}

/// Which key stops the pictures from changing, wrapped to the width of a grid.
pub struct PauseHint(pub Text);

impl PauseHint {
    fn lines(&self, cx: &Context) -> Vec<Text> {
        text::wrap(cx.host, &tooltip_key_usage("jei.tooltip.recipe.slot.options", self.0.clone()), WIDEST)
    }
}

impl TooltipComponent for PauseHint {
    fn size(&self, cx: &Context) -> [i32; 2] {
        let lines = self.lines(cx);
        [lines.iter().map(|line| text::width(cx.host, line)).max().unwrap_or(0), lines.len() as i32 * 10]
    }
    fn draw(&self, cx: &Context, draw: &mut dyn DrawContext, x: f32, y: f32) {
        for (i, line) in self.lines(cx).iter().enumerate() {
            text::draw(draw, line, [x, y + i as f32 * 10.0], WHITE, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn grid(count: usize) -> IngredientGrid {
        IngredientGrid::new(vec![CustomIngredient::new(IngredientType::new("test"), ()).into(); count])
    }

    #[test]
    fn a_grid_has_ten_columns_and_four_rows_at_most() {
        assert_eq!((grid(7).columns, grid(7).rows, grid(7).hidden), (7, 1, 0));
        assert_eq!((grid(40).columns, grid(40).rows, grid(40).hidden), (10, 4, 0));
        assert_eq!((grid(41).columns, grid(41).rows, grid(41).hidden), (10, 4, 1));
        assert_eq!(WIDEST, 204);
    }
    #[test]
    fn the_wheel_stops_at_the_end() {
        let grid = grid(60);
        assert!(!grid.scroll(1.0));
        assert!(grid.scroll(-1.0));
        assert!((0..100).any(|_| !grid.scroll(-1.0)));
        assert!(!grid.scroll(-1.0));
    }
}
