//! `IconButton`: a button with a picture on it.
use crate::api::{Context, Picture, Rect, RenderContext};
use crate::api::{button_background, click_sound};
use crate::input::{Input, Pressed};
use crate::gui::colors::{self, GuiColor};
use crate::text;
use mod_api::{DrawContext, Text};

/// A button with a picture. What it does belongs to whoever has it.
#[derive(Clone)]
pub struct IconButton {
    /// Where it is.
    pub area: Rect,
    /// What is on it.
    pub icon: Option<Picture>,
    /// Whether it can be used.
    pub active: bool,
    /// Whether it is there.
    pub visible: bool,
    /// Whether it looks held down.
    pub forced: bool,
    pressed: bool,
}

impl Default for IconButton {
    fn default() -> Self {
        Self { area: Rect::default(), icon: None, active: true, visible: true, forced: false, pressed: false }
    }
}

impl IconButton {
    /// One with this picture.
    pub fn new(icon: Picture) -> Self {
        Self { icon: Some(icon), ..Self::default() }
    }
    /// `isMouseOver`.
    pub fn is_over(&self, mouse: [f64; 2]) -> bool {
        self.visible && self.area.contains(mouse[0], mouse[1])
    }
    /// Draws it.
    pub fn draw(&self, cx: &Context, draw: &mut dyn DrawContext, mouse: [f64; 2]) {
        if self.area.is_empty() || !self.visible {
            return;
        }
        let pressed = self.pressed || self.forced;
        button_background(self.active, self.is_over(mouse), pressed).draw(draw, self.area);
        if let Some(icon) = &self.icon {
            let down = if pressed { 0.5 } else { 0.0 };
            // On a whole dot of the screen, or the picture's edge falls between two.
            let scale = cx.host.gui_scale().unwrap_or(1) as f32;
            let whole = |at: f32| (at * scale + 0.5).floor() / scale;
            let at = |start: i32, side: i32, icon: i32| whole(start as f32 + (side - icon) as f32 / 2.0 + down);
            icon.draw(cx, draw, at(self.area.x, self.area.w, icon.width()), at(self.area.y, self.area.h, icon.height()), RenderContext::Icon);
        }
    }
    /// A press on it: the left button, with whatever is held, or `shortcut`.
    pub fn press(&mut self, input: &Input, shortcut: bool) -> bool {
        let hit = self.active && self.is_over(input.mouse) && (input.pressed == Pressed::Mouse(0) || shortcut);
        self.pressed |= hit;
        hit
    }
    /// Lets go. True when the button has to do its work.
    pub fn release(&mut self, cx: &Context, input: &Input) -> bool {
        self.pressed = false;
        let on = self.active && self.is_over(input.mouse);
        if on {
            click_sound(cx);
        }
        on
    }
    /// Something else happened: it does nothing.
    pub fn cancel(&mut self) {
        self.pressed = false;
    }
}

/// `PageNavigation.draw`: two arrows with the number of the page between them.
pub fn draw_pages(cx: &Context, draw: &mut dyn DrawContext, mouse: [f64; 2], area: Rect, words: &str, next: &IconButton, back: &IconButton) {
    if area.is_empty() {
        return;
    }
    draw.fill([back.area.right() as f32, back.area.y as f32, (next.area.x - back.area.right()) as f32, next.area.h as f32], colors::get(GuiColor::PageNavigationBackground));
    let words = Text::literal(words);
    let center = area.center(text::width(cx.host, &words), text::LINE);
    if center.w <= area.w - back.area.w - next.area.w {
        text::draw(draw, &words, [center.x as f32, center.y as f32], colors::get(GuiColor::PageNavigationText), true);
    }
    next.draw(cx, draw, mouse);
    back.draw(cx, draw, mouse);
}
