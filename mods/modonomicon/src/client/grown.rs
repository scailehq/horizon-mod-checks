//! Lets another mod draw in a book, bigger or smaller than it thinks: `pose().scale`. The game can only move what a mod draws.
use mod_api::client::hud_layout::PoseOp;
use mod_api::{CursorShape, DrawContext, GuiClipRefusal, GuiDraw, GuiVertex, ItemKey, ItemStack, Text, TextFormError};

/// What isn't drawn when a mod asks for it.
pub const NOTHING: &str = "modonomicon:gui/sprites/nothing";

pub struct Grown<'a> {
    pub draw: &'a mut dyn DrawContext,
    pub scale: f32,
}

impl Grown<'_> {
    fn all<const N: usize>(&self, values: [f32; N]) -> [f32; N] {
        values.map(|value| value * self.scale)
    }
}

impl DrawContext for Grown<'_> {
    fn size(&self) -> [f32; 2] {
        self.draw.size().map(|side| side / self.scale)
    }

    fn fill(&mut self, rect: [f32; 4], argb: u32) {
        self.draw.fill(self.all(rect), argb);
    }

    fn fill_gradient(&mut self, rect: [f32; 4], top: u32, bottom: u32) {
        self.draw.fill_gradient(self.all(rect), top, bottom);
    }

    fn quad(&mut self, points: [[f32; 2]; 4], argb: u32) {
        self.draw.quad(points.map(|point| self.all(point)), argb);
    }

    fn triangles(&mut self, triangles: &[[GuiVertex; 3]]) {
        let grown = |vertex: GuiVertex| GuiVertex { pos: self.all(vertex.pos), argb: vertex.argb };
        let all: Vec<_> = triangles.iter().map(|corners| corners.map(grown)).collect();
        self.draw.triangles(&all);
    }

    fn sprite(&mut self, name: &str, src: [f32; 4], dst: [f32; 4], tint: Option<u32>) -> bool {
        self.draw.sprite(name, src, self.all(dst), tint)
    }

    fn sprite_quad(&mut self, name: &str, corners: [[f32; 2]; 4], uv: [[f32; 2]; 4], tint: Option<u32>) -> bool {
        self.draw.sprite_quad(name, corners.map(|corner| self.all(corner)), uv, tint)
    }

    fn gui_nine_slice(&mut self, sprite: &str, rect: [f32; 4], color: u32) {
        if sprite != NOTHING {
            self.draw.gui_nine_slice(sprite, self.all(rect), color);
        }
    }

    fn tiled_sprite(&mut self, sprite: &str, rect: [f32; 4], size: f32, argb: u32) -> bool {
        self.draw.tiled_sprite(sprite, self.all(rect), size * self.scale, argb)
    }

    fn item(&mut self, item: ItemKey, at: [f32; 2], size: f32) -> bool {
        self.draw.item(item, self.all(at), size * self.scale)
    }

    fn item_stack(&mut self, stack: &ItemStack, at: [f32; 2], size: f32) -> bool {
        self.draw.item_stack(stack, self.all(at), size * self.scale)
    }

    fn gui_draw_item_with(&mut self, stack: &ItemStack, at: [f32; 2], text: Option<&str>) {
        if self.scale == 1.0 {
            return self.draw.gui_draw_item_with(stack, at, text);
        }
        if !self.item_stack(stack, at, 16.0) {
            return;
        }
        let number = (stack.count() != 1).then(|| stack.count().to_string());
        if let Some(text) = text.map(str::to_owned).or(number) {
            let wide = self.draw.text_width(&text);
            self.text(&text, [at[0] + 17.0 - wide, at[1] + 9.0], u32::MAX, true);
        }
    }

    fn text(&mut self, text: &str, at: [f32; 2], argb: u32, shadow: bool) {
        self.text_scaled(text, at, argb, shadow, 1.0);
    }

    fn text_scaled(&mut self, text: &str, at: [f32; 2], argb: u32, shadow: bool, scale: f32) {
        self.draw.text_scaled(text, self.all(at), argb, shadow, scale * self.scale);
    }

    fn text_width(&self, text: &str) -> f32 {
        self.draw.text_width(text)
    }

    fn fluid(&mut self, fluid: &str, at: [f32; 2], size: f32) {
        self.draw.fluid(fluid, self.all(at), size * self.scale);
    }

    fn gui_paint(&mut self, draws: &[GuiDraw]) -> Result<(), TextFormError> {
        if self.scale == 1.0 {
            return self.draw.gui_paint(draws);
        }
        let mut all = vec![GuiDraw::Push(vec![PoseOp::Scale(self.scale, self.scale)])];
        all.extend_from_slice(draws);
        all.push(GuiDraw::Pop);
        self.draw.gui_paint(&all)
    }

    fn gui_tooltip(&mut self, lines: &[Text], at: [f32; 2]) -> Result<(), TextFormError> {
        self.draw.gui_tooltip(lines, self.all(at))
    }

    fn push_clip(&mut self, rect: [f32; 4]) -> Result<(), GuiClipRefusal> {
        self.draw.push_clip(self.all(rect))
    }

    fn pop_clip(&mut self) -> Result<(), GuiClipRefusal> {
        self.draw.pop_clip()
    }

    fn request_cursor(&mut self, shape: CursorShape) {
        self.draw.request_cursor(shape);
    }

    fn push_translation(&mut self) -> bool {
        self.draw.push_translation()
    }

    fn translate(&mut self, by: [f32; 2]) -> bool {
        self.draw.translate(self.all(by))
    }

    fn translation(&self) -> [f32; 2] {
        self.draw.translation().map(|side| side / self.scale)
    }

    fn pop_translation(&mut self) -> bool {
        self.draw.pop_translation()
    }

    fn game_time_delta_ticks(&self) -> f32 {
        self.draw.game_time_delta_ticks()
    }
}
