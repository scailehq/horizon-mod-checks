//! What JEI puts on the screen.
pub mod colors;
pub mod grid_tooltip;
pub mod icon_button;
pub mod pinned;
pub mod scroll;
pub mod tooltip;

use crate::api::Rect;
use mod_api::DrawContext;

/// Draws in only a part of the screen. `rect` moves with the drawing.
pub fn clipped(draw: &mut dyn DrawContext, rect: Rect, f: impl FnOnce(&mut dyn DrawContext)) {
    let clipped = draw.push_clip(rect.f32()).is_ok();
    let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(draw)));
    if clipped {
        let _ = draw.pop_clip();
    }
    if let Err(cause) = done {
        std::panic::resume_unwind(cause);
    }
}
