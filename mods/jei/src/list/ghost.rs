//! Dragging out of the lists: an ingredient onto a screen of another mod (`GhostIngredientDrag`,
//! `GhostIngredientDragManager`, `GhostIngredientReturning`), and when a drag begins.
use super::sides::List;
use crate::api::*;
use crate::gui::colors::{self, GuiColor};
use mod_api::DrawContext;
use std::sync::Arc;

/// `canStart`: when something that is held begins to move.
#[derive(Clone, Copy, Debug)]
pub struct Start {
    mouse: [f64; 2],
    origin: Rect,
    after: u64,
}

impl Start {
    /// The mouse went down on something at `origin`.
    pub fn new(cx: &Context, mouse: [f64; 2], origin: Rect) -> Self {
        Self { mouse, origin, after: cx.host.millis() + crate::config::get().input.drag_delay.max(0) as u64 }
    }
    /// Held long enough, and more than 8 pixels away.
    pub fn is_dragged(&self, cx: &Context, mouse: [f64; 2]) -> bool {
        if cx.host.millis() < self.after {
            return false;
        }
        let area = self.origin;
        let center = if area.is_empty() {
            self.mouse
        } else if area.contains(mouse[0], mouse[1]) {
            return false;
        } else {
            [f64::from(area.x) + f64::from(area.w) / 2.0, f64::from(area.y) + f64::from(area.h) / 2.0]
        };
        (center[0] - mouse[0]).powi(2) + (center[1] - mouse[1]).powi(2) > 64.0
    }
}

struct Drag {
    from: List,
    handlers: Vec<(Arc<dyn GhostHandler>, Vec<GhostTarget>)>,
    ingredient: TypedIngredient,
    start: Start,
}

/// It wasn't dropped anywhere: it flies back.
struct Returning {
    to: List,
    ingredient: TypedIngredient,
    from: [f32; 2],
    by: [f32; 2],
    start: u64,
    lasts: u64,
}

/// `GhostIngredientDragManager`, for all the lists.
#[derive(Default)]
pub struct Ghosts {
    drag: Option<Drag>,
    hovered: Option<TypedIngredient>,
    places: Vec<Rect>,
    returning: Vec<Returning>,
}

fn guard<T>(run: impl FnOnce() -> T) -> Option<T> {
    crate::log::guard(|| "A mod's ghost ingredient handler crashed".into(), run)
}

fn draw_places(draw: &mut dyn DrawContext, mouse: [f64; 2], places: impl IntoIterator<Item = Rect>) {
    for place in places {
        draw.fill(place.f32(), colors::get(if place.contains(mouse[0], mouse[1]) { GuiColor::GhostHover } else { GuiColor::GhostTarget }));
    }
}

impl Ghosts {
    /// `beginDrag`: takes an ingredient up. False when there is nowhere to drop it.
    pub fn take(&mut self, cx: &Context, screen: &Screen, from: List, ingredient: &TypedIngredient, start: Start) -> bool {
        let handlers: Vec<_> = cx.jei.screens().ghosts(screen).into_iter().filter_map(|handler| {
            let targets = guard(|| handler.targets(cx, screen, ingredient, true))?;
            (!targets.is_empty()).then_some((handler, targets))
        }).collect();
        if handlers.is_empty() {
            return false;
        }
        self.drag = Some(Drag { from, handlers, ingredient: ingredient.clone(), start });
        true
    }
    /// `finishDrag`: it is let go.
    pub fn drop(&mut self, cx: &Context, screen_width: i32, mouse: [f64; 2]) {
        self.forget();
        let Some(drag) = self.drag.take() else { return };
        if !drag.start.is_dragged(cx, mouse) {
            return;
        }
        for (handler, targets) in &drag.handlers {
            let hit = targets.iter().find(|target| target.area.contains(mouse[0], mouse[1]));
            guard(|| {
                if let Some(target) = hit {
                    (target.accept)(cx, &drag.ingredient);
                }
                handler.complete(cx);
            });
            if hit.is_some() {
                return;
            }
        }
        let origin = drag.start.origin;
        if origin.is_empty() {
            return;
        }
        let from = [mouse[0] as f32 - 8.0, mouse[1] as f32 - 8.0];
        let by = [origin.x as f32 - from[0], origin.y as f32 - from[1]];
        let lasts = (500.0 / screen_width.max(1) as f32 * by[0].hypot(by[1])).round() as u64;
        self.returning.push(Returning { to: drag.from, ingredient: drag.ingredient, from, by, start: cx.host.millis(), lasts });
    }
    /// `stopDrag`: something came in between.
    pub fn stop(&mut self, cx: &Context) {
        self.forget();
        if let Some(drag) = self.drag.take() {
            for (handler, _) in drag.handlers {
                guard(|| handler.complete(cx));
            }
        }
    }
    fn forget(&mut self) {
        self.hovered = None;
        self.places.clear();
    }
    /// `drawGhostIngredientHighlights`: where it can go. `hovered` is what the mouse is on in a list.
    pub fn draw_places(&mut self, cx: &Context, draw: &mut dyn DrawContext, screen: &Screen, mouse: [f64; 2], hovered: Option<&TypedIngredient>, cheats: bool) {
        if let Some(drag) = &self.drag {
            let places = drag.handlers.iter().filter(|(handler, _)| handler.highlight_targets()).flat_map(|(_, targets)| targets.iter().map(|target| target.area));
            draw_places(draw, mouse, places);
            return;
        }
        let same = match (hovered, &self.hovered) {
            (Some(a), Some(b)) => a.is(b),
            (None, None) => true,
            _ => false,
        };
        if !same {
            self.hovered = hovered.cloned();
            self.places = hovered.map(|ingredient| {
                cx.jei.screens().ghosts(screen).iter().filter(|handler| handler.highlight_targets()).filter_map(|handler| guard(|| handler.targets(cx, screen, ingredient, false))).flatten().map(|target| target.area).collect()
            }).unwrap_or_default();
        }
        if !cheats {
            draw_places(draw, mouse, self.places.iter().copied());
        }
    }
    /// What is dragged, and what flies back. Only of lists that are `shown`.
    pub fn draw_items(&mut self, cx: &Context, draw: &mut dyn DrawContext, mouse: [f64; 2], shown: impl Fn(List) -> bool) {
        let mut item = |ingredient: &TypedIngredient, [x, y]: [f32; 2]| cx.jei.ingredients().draw(cx.host, draw, ingredient, x, y, RenderContext::Ingredient);
        if let Some(drag) = self.drag.as_ref().filter(|drag| shown(drag.from) && drag.start.is_dragged(cx, mouse)) {
            item(&drag.ingredient, mouse.map(|at| at.floor() as f32 - 8.0));
        }
        let now = cx.host.millis();
        self.returning.retain(|returning| {
            if !shown(returning.to) {
                return true;
            }
            let gone = now.saturating_sub(returning.start);
            let part = if returning.lasts == 0 { 1.0 } else { (gone as f64 / returning.lasts as f64).min(1.0) };
            let at = |i: usize| returning.from[i] + (f64::from(returning.by[i]) * part).round() as f32;
            item(&returning.ingredient, [at(0), at(1)]);
            gone <= returning.lasts
        });
    }
}

/// `GhostIngredientQuickMoveManager`: puts it in the first good place.
pub fn quick_move(cx: &Context, screen: &Screen, ingredient: &TypedIngredient) {
    for handler in cx.jei.screens().ghosts(screen) {
        if guard(|| handler.quick_move(cx, screen, ingredient)).unwrap_or_default() {
            break;
        }
    }
}
