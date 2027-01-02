//! Draws as Java's `GuiGraphicsExtractor`: what is drawn can be moved and made smaller, pictures keep their edges, and
//! one text can stand beside the mouse.
use super::grown::Grown;
use super::tip::Tip;
use crate::json::{Value, object};
use crate::model::Icon;
use crate::model::theme::Sprite;
use mod_api::client::hud_layout::{Blend, PoseOp};
use mod_api::{ClientHost, DrawContext, GuiDraw, GuiVertex, Identifier, ItemStack, PackType, Text};
use std::cell::RefCell;
use std::collections::HashMap;

pub const WHITE: u32 = u32::MAX;

/// `[x, y, width, height]`.
pub type Rect = [i32; 4];

pub fn holds([x, y, width, height]: Rect, at: [f32; 2]) -> bool {
    at[0] >= x as f32 && at[1] >= y as f32 && at[0] < (x + width) as f32 && at[1] < (y + height) as f32
}

/// `GuiSpriteScaling`: how a picture fills a place of another size.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Scaling {
    #[default]
    Stretch,
    Tile([i32; 2]),
    Nine { size: [i32; 2], border: [i32; 4], stretch_inner: bool },
}

impl Scaling {
    /// From a `.png.mcmeta` file. The border is left, top, right and bottom.
    pub fn read(json: &Value) -> Option<Scaling> {
        let scaling = &json["gui"]["scaling"];
        let number = |name: &str| scaling[name].as_i64().map(|number| number as i32).filter(|number| *number > 0);
        match scaling["type"].as_str()? {
            "tile" => Some(Scaling::Tile([number("width")?, number("height")?])),
            "nine_slice" => {
                let side = |name: &str| object(&scaling["border"]).get(name).and_then(Value::as_i64);
                let border = match scaling["border"].as_i64() {
                    Some(all) => [all as i32; 4],
                    None => ["left", "top", "right", "bottom"].map(|name| side(name).unwrap_or(0) as i32),
                };
                let stretch_inner = scaling["stretch_inner"] == true;
                Some(Scaling::Nine { size: [number("width")?, number("height")?], border, stretch_inner })
            }
            _ => None,
        }
    }

    /// The parts of a picture that fill a place, each with where it goes. A part is stretched when their sizes differ.
    pub fn parts(self, own: [i32; 2], [width, height]: [i32; 2]) -> ([i32; 2], Vec<(Rect, Rect)>) {
        let mut parts = Vec::new();
        let size = match self {
            Scaling::Stretch => {
                parts.push(([0, 0, own[0], own[1]], [0, 0, width, height]));
                own
            }
            Scaling::Tile(size) => {
                tile(&mut parts, [0, 0, size[0], size[1]], [0, 0, width, height]);
                size
            }
            Scaling::Nine { size, border: [left, top, right, bottom], stretch_inner } => {
                let (left, right) = (left.min(width / 2), right.min(width / 2));
                let (top, bottom) = (top.min(height / 2), bottom.min(height / 2));
                let cut = |first: i32, last: i32, all: i32| [(0, first), (first, all - first - last), (all - last, last)];
                let (from_x, to_x) = (cut(left, right, size[0]), cut(left, right, width));
                let (from_y, to_y) = (cut(top, bottom, size[1]), cut(top, bottom, height));
                for row in 0..3 {
                    for column in 0..3 {
                        let from = [from_x[column].0, from_y[row].0, from_x[column].1, from_y[row].1];
                        let to = [to_x[column].0, to_y[row].0, to_x[column].1, to_y[row].1];
                        if stretch_inner { parts.push((from, to)) } else { tile(&mut parts, from, to) }
                    }
                }
                size
            }
        };
        parts.retain(|(from, to)| from[2] > 0 && from[3] > 0 && to[2] > 0 && to[3] > 0);
        (size, parts)
    }
}

/// Lays a part of a picture beside itself until the place is full.
fn tile(parts: &mut Vec<(Rect, Rect)>, [u, v, wide, high]: Rect, [x, y, width, height]: Rect) {
    if wide <= 0 || high <= 0 {
        return;
    }
    for down in (0..height).step_by(high as usize) {
        for right in (0..width).step_by(wide as usize) {
            let (w, h) = (wide.min(width - right), high.min(height - down));
            parts.push(([u, v, w, h], [x + right, y + down, w, h]));
        }
    }
}

/// How pictures are scaled and how big they are. The game's files are asked once.
#[derive(Default)]
pub struct Pictures(RefCell<HashMap<String, (Scaling, [i32; 2])>>);

impl Pictures {
    pub fn forget(&self) {
        self.0.borrow_mut().clear();
    }

    fn get(&self, host: &dyn ClientHost, id: &str) -> (Scaling, [i32; 2]) {
        if let Some(known) = self.0.borrow().get(id) {
            return *known;
        }
        let read = || {
            let (space, path) = id.split_once(':')?;
            let file = Identifier::parse(&format!("{space}:textures/gui/sprites/{path}.png.mcmeta")).ok()?;
            let bytes = host.resource(PackType::ClientResources, &file)?;
            Scaling::read(&serde_json::from_slice(&bytes).ok()?)
        };
        // A picture that isn't there is the pink and black one.
        let size = Identifier::parse(id).ok().and_then(|id| host.gui_sprite(&id)).map_or([16; 2], |at| at.size.map(|side| side as i32));
        let found = (read().unwrap_or_default(), size);
        self.0.borrow_mut().insert(id.to_owned(), found);
        found
    }

    /// `GuiSprite.width` and `height`.
    pub fn size(&self, host: &dyn ClientHost, sprite: &Sprite) -> [i32; 2] {
        if sprite.width >= 0 && sprite.height >= 0 {
            return [sprite.width, sprite.height];
        }
        self.get(host, &sprite.id).1
    }
}

/// Where drawn things go: this much bigger, then this far.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub scale: f32,
    pub at: [f32; 2],
}

const HERE: Pose = Pose { scale: 1.0, at: [0.0; 2] };

pub struct Canvas<'a> {
    pub host: &'a dyn ClientHost,
    pub draw: &'a mut dyn DrawContext,
    pub pictures: &'a Pictures,
    /// The text beside the mouse, drawn over everything of a screen.
    pub tip: Option<Tip>,
    /// Whether an animal was drawn already.
    pub animal: bool,
    /// `setTooltip` of a screen: the last one counts, when nothing else has a text there.
    hint: Option<Tip>,
    /// The item that the hint is about: `tooltipStack`.
    about: Option<ItemStack>,
    pose: Pose,
    before: Vec<Pose>,
    /// Drawn together, before anything that isn't a [`GuiDraw`].
    waiting: Vec<GuiDraw>,
    /// The pose of what waits last.
    put: Pose,
}

impl<'a> Canvas<'a> {
    pub fn new(host: &'a dyn ClientHost, draw: &'a mut dyn DrawContext, pictures: &'a Pictures) -> Canvas<'a> {
        Canvas { host, draw, pictures, tip: None, animal: false, hint: None, about: None, pose: HERE, before: Vec::new(), waiting: Vec::new(), put: HERE }
    }

    pub fn screen(&self) -> [i32; 2] {
        self.draw.size().map(|side| side as i32)
    }

    // `pose()`.

    pub fn push(&mut self) {
        self.before.push(self.pose);
    }

    pub fn pop(&mut self) {
        if let Some(pose) = self.before.pop() {
            self.pose = pose;
        }
    }

    pub fn shift(&mut self, x: f32, y: f32) {
        self.pose.at[0] += x * self.pose.scale;
        self.pose.at[1] += y * self.pose.scale;
    }

    pub fn scale(&mut self, by: f32) {
        self.pose.scale *= by;
    }

    /// Where a place is on the screen.
    pub fn on_screen(&self, [x, y]: [f32; 2]) -> [f32; 2] {
        [x * self.pose.scale + self.pose.at[0], y * self.pose.scale + self.pose.at[1]]
    }

    /// Lets another mod draw here, as big as everything is now.
    #[cfg_attr(not(feature = "jei"), allow(dead_code))]
    pub fn grown(&mut self, draw: impl FnOnce(&mut dyn DrawContext)) {
        self.flush();
        let Pose { scale, at: [x, y] } = self.pose;
        self.draw.translate([x, y]);
        draw(&mut Grown { draw: &mut *self.draw, scale });
        self.draw.translate([-x, -y]);
    }

    fn add(&mut self, what: GuiDraw) {
        if self.put != self.pose {
            if self.put != HERE {
                self.waiting.push(GuiDraw::Pop);
            }
            if self.pose != HERE {
                let Pose { scale, at } = self.pose;
                self.waiting.push(GuiDraw::Push(vec![PoseOp::Translate(at[0], at[1]), PoseOp::Scale(scale, scale)]));
            }
            self.put = self.pose;
        }
        self.waiting.push(what);
    }

    /// Draws what waits.
    pub fn flush(&mut self) {
        if self.waiting.is_empty() {
            return;
        }
        if self.put != HERE {
            self.waiting.push(GuiDraw::Pop);
            self.put = HERE;
        }
        let all = std::mem::take(&mut self.waiting);
        if let Err(why) = self.draw.gui_paint(&all) {
            crate::log::error(&format!("Something of a book can't be drawn: {why:?}"));
        }
    }

    /// `enableScissor`, with the right and bottom side as Java has them.
    pub fn clip(&mut self, left: i32, top: i32, right: i32, bottom: i32) {
        self.flush();
        let [x, y] = self.on_screen([left as f32, top as f32]);
        let [to_x, to_y] = self.on_screen([right as f32, bottom as f32]);
        let rect = [x.floor(), y.floor(), (to_x - x).floor().max(0.0), (to_y - y).floor().max(0.0)];
        if let Err(why) = self.draw.push_clip(rect) {
            crate::log::error(&format!("A part of a book can't be cut off: {why:?}"));
        }
    }

    pub fn unclip(&mut self) {
        self.flush();
        let _ = self.draw.pop_clip();
    }

    pub fn fill(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, color: u32) {
        if color >> 24 != 0 && x0 != x1 && y0 != y1 {
            self.add(GuiDraw::Fill { x0: x0.min(x1), y0: y0.min(y1), x1: x0.max(x1), y1: y0.max(y1), color });
        }
    }

    pub fn fill_down(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, top: u32, bottom: u32) {
        let corner = |x: i32, y: i32, argb: u32| GuiVertex { pos: [x as f32, y as f32], argb };
        let [a, b, c, d] = [corner(x0, y0, top), corner(x0, y1, bottom), corner(x1, y1, bottom), corner(x1, y0, top)];
        self.triangles(vec![[a, b, c], [c, d, a]]);
    }

    /// `outline`.
    pub fn outline(&mut self, x: i32, y: i32, width: i32, height: i32, color: u32) {
        self.fill(x, y, x + width, y + 1, color);
        self.fill(x, y + height - 1, x + width, y + height, color);
        self.fill(x, y + 1, x + 1, y + height - 1, color);
        self.fill(x + width - 1, y + 1, x + width, y + height - 1, color);
    }

    pub fn triangles(&mut self, all: Vec<[GuiVertex; 3]>) {
        if !all.is_empty() {
            self.add(GuiDraw::Triangles(all));
        }
    }

    // Pictures.

    /// `GuiSprite.extractRenderState`.
    pub fn sprite(&mut self, sprite: &Sprite, x: i32, y: i32) {
        self.sprite_tinted(sprite, x, y, sprite.tint);
    }

    pub fn sprite_tinted(&mut self, sprite: &Sprite, x: i32, y: i32, tint: u32) {
        let [width, height] = self.pictures.size(self.host, sprite);
        self.sprite_named(&sprite.id, [x, y, width, height], tint);
    }

    pub fn sprite_in(&mut self, sprite: &Sprite, rect: Rect) {
        self.sprite_named(&sprite.id, rect, sprite.tint);
    }

    /// `blitSprite`.
    pub fn sprite_named(&mut self, id: &str, [x, y, width, height]: Rect, tint: u32) {
        if width <= 0 || height <= 0 || tint >> 24 == 0 {
            return;
        }
        let (scaling, own) = self.pictures.get(self.host, id);
        let whole = |region: Option<[i32; 4]>, [x, y, w, h]: Rect| GuiDraw::Sprite {
            sprite: id.to_owned().into(),
            x,
            y,
            w,
            h,
            region,
            color: tint,
            blend: Blend::Textured,
        };
        let same = matches!(scaling, Scaling::Tile(size) | Scaling::Nine { size, .. } if size == [width, height]);
        if scaling == Scaling::Stretch || same {
            self.add(whole(None, [x, y, width, height]));
            return;
        }
        let (size, parts) = scaling.parts(own, [width, height]);
        for (from, to) in parts {
            let to = [x + to[0], y + to[1], to[2], to[3]];
            if from[2..] == to[2..] {
                self.add(whole(Some([size[0], size[1], from[0], from[1]]), to));
                continue;
            }
            // Only the inside of a few pictures is stretched, and this draws no part bigger than it is.
            self.flush();
            let share = [0, 1].map(|axis| own[axis] as f32 / size[axis] as f32);
            let from = [0, 1, 2, 3].map(|side| from[side] as f32 * share[side % 2]);
            let [left, top] = self.on_screen([to[0] as f32, to[1] as f32]);
            let place = [left, top, to[2] as f32 * self.pose.scale, to[3] as f32 * self.pose.scale];
            self.draw.sprite(id, from, place, Some(tint));
        }
    }

    /// `blitSprite` of a picture that blocks have.
    pub fn block_sprite(&mut self, id: &str, [x, y, w, h]: Rect, color: u32) {
        self.add(GuiDraw::AtlasSprite { sprite: id.to_owned().into(), x, y, w, h, color });
    }

    /// `blit` of a file: `from` and `size` in dots of a picture that counts as `whole` big.
    pub fn picture(&mut self, id: &str, [x, y, w, h]: Rect, from: [f32; 2], size: [i32; 2], whole: [i32; 2]) {
        let Ok(id) = Identifier::parse(id) else { return };
        if w <= 0 || h <= 0 || whole[0] == 0 || whole[1] == 0 || !from.iter().all(|side| side.is_finite()) {
            return;
        }
        self.add(GuiDraw::Texture { id, x, y, w, h, uv: from, src: size, tex: whole, color: WHITE });
    }

    /// `blit` of a part that has another size than its place.
    pub fn picture_part(&mut self, id: &str, rect: Rect, from: [i32; 2], size: [i32; 2], whole: [i32; 2]) {
        self.picture(id, rect, from.map(|side| side as f32), size, whole);
    }

    /// `BookIcon.render`.
    pub fn icon(&mut self, icon: &Icon, x: i32, y: i32) {
        match icon {
            Icon::Picture { file, size } => self.picture(file, [x, y, 16, 16], [0.0; 2], *size, *size),
            Icon::Item(Some(stack)) => self.item(stack, x, y),
            Icon::Item(None) => {}
        }
    }

    /// `item`: only its picture, without a number or how worn it is.
    pub fn item(&mut self, stack: &ItemStack, x: i32, y: i32) {
        self.flush();
        let at = self.on_screen([x as f32, y as f32]);
        let whole = stack.damage_component().filter(|damage| *damage != 0).map(|_| {
            let mut whole = stack.clone();
            whole.set_damage(0);
            whole
        });
        self.draw.item_stack(whole.as_ref().unwrap_or(stack), at, 16.0 * self.pose.scale);
    }

    /// `item` and `itemDecorations`.
    pub fn item_told(&mut self, stack: &ItemStack, x: i32, y: i32, count: Option<&str>) {
        self.flush();
        let at = self.on_screen([x as f32, y as f32]);
        if !self.draw.item_stack(stack, at, 16.0 * self.pose.scale) {
            return;
        }
        let number = (stack.count() != 1).then(|| stack.count().to_string());
        if let Some(count) = count.map(str::to_owned).or(number) {
            let text = Text::literal(count);
            let wide = self.width(&text);
            self.text(&text, x + 17 - wide, y + 9, WHITE, true);
        }
    }

    // Texts.

    pub fn width(&self, text: &Text) -> i32 {
        self.host.text_width(text).unwrap_or_default()
    }

    pub fn text(&mut self, text: &Text, x: i32, y: i32, color: u32, shadow: bool) {
        if color >> 24 != 0 {
            self.add(GuiDraw::Text { text: text.clone(), x, y, color, shadow });
        }
    }

    /// `TextRenderHelper.drawString`: at a place between two dots.
    pub fn text_at(&mut self, text: &Text, x: f32, y: f32, color: u32, shadow: bool) {
        self.push();
        self.shift(x - x.floor(), y - y.floor());
        self.text(text, x.floor() as i32, y.floor() as i32, color, shadow);
        self.pop();
    }

    /// `drawCenteredStringNoShadow`.
    pub fn centered(&mut self, text: &Text, x: i32, y: i32, color: u32) {
        let left = x as f32 - self.width(text) as f32 / 2.0;
        self.text_at(text, left, y as f32, color, false);
    }

    // What stands beside the mouse.

    /// `setTooltipForNextFrame`: the first one counts, except for what the keyboard is on.
    pub fn tooltip(&mut self, tip: Tip) {
        if !tip.is_empty() && (self.tip.is_none() || tip.replaces()) {
            self.tip = Some(tip);
        }
    }

    pub fn hint(&mut self, tip: Tip) {
        self.hint = Some(tip);
        self.about = None;
    }

    /// `setTooltipStack`.
    pub fn hint_item(&mut self, tip: Tip, stack: ItemStack) {
        self.hint = Some(tip);
        self.about = Some(stack);
    }

    /// The item that the mouse is on.
    pub fn told_item(&self) -> Option<&ItemStack> {
        self.about.as_ref()
    }

    /// `resetTooltip`.
    pub fn no_hint(&mut self) {
        self.hint = None;
        self.about = None;
    }

    /// One screen is drawn. What it says beside the mouse goes over it.
    pub fn done(&mut self) {
        self.before.clear();
        self.pose = HERE;
        self.about = None;
        if let Some(hint) = self.hint.take() {
            self.tooltip(hint);
        }
        if let Some(tip) = self.tip.take() {
            tip.draw(self);
        }
        self.flush();
    }
}

/// `ARGB.colorFromFloat`.
pub fn color(alpha: f32, red: f32, green: f32, blue: f32) -> u32 {
    let part = |share: f32| (share * 255.0).floor() as i32 as u32 & 0xFF;
    part(alpha) << 24 | part(red) << 16 | part(green) << 8 | part(blue)
}

/// `ARGB.multiply`.
pub fn multiply(a: u32, b: u32) -> u32 {
    if a == WHITE {
        return b;
    }
    if b == WHITE {
        return a;
    }
    let part = |by: u32| ((a >> by & 0xFF) * (b >> by & 0xFF) / 255) << by;
    part(24) | part(16) | part(8) | part(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_frame_keeps_its_corners() {
        let json = json!({ "gui": { "scaling": { "type": "nine_slice", "width": 12, "height": 10,
            "border": { "left": 3, "right": 3, "top": 1, "bottom": 1 } } } });
        let scaling = Scaling::read(&json).unwrap();
        let (size, parts) = scaling.parts([12, 10], [20, 10]);
        assert_eq!(size, [12, 10]);
        let area: i32 = parts.iter().map(|(_, to)| to[2] * to[3]).sum();
        assert_eq!(area, 200);
        assert!(parts.iter().all(|(from, to)| from[2..] == to[2..]));
        assert_eq!(parts[0], ([0, 0, 3, 1], [0, 0, 3, 1]));
        assert!(parts.contains(&([9, 9, 3, 1], [17, 9, 3, 1])));
        // Two and a bit of the middle: 6, 6 and 2 dots.
        assert!(parts.contains(&([3, 0, 2, 1], [15, 0, 2, 1])));
    }

    #[test]
    fn a_small_place_has_only_corners() {
        let scaling = Scaling::Nine { size: [16, 16], border: [6; 4], stretch_inner: false };
        let (_, parts) = scaling.parts([16, 16], [4, 4]);
        assert_eq!(parts.len(), 4);
        assert!(parts.contains(&([14, 14, 2, 2], [2, 2, 2, 2])));
    }

    #[test]
    fn colors_are_multiplied_as_in_java() {
        assert_eq!(color(1.0, 0.8, 0.8, 0.8), 0xFFCC_CCCC);
        assert_eq!(multiply(0xFFCC_CCCC, 0xFF80_FF00), 0xFF66_CC00);
        assert_eq!(multiply(WHITE, 0x1234_5678), 0x1234_5678);
    }
}
