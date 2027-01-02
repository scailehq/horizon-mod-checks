//! Pictures for pages, tabs and buttons: `IDrawable` and what `IGuiHelper` makes.
use super::{Context, RenderContext, TypedIngredient};
use mod_api::{DrawContext, GuiDraw, Identifier, Text};
use std::sync::Arc;
use std::time::Instant;

/// The colour that leaves a picture as it is.
pub(crate) const WHITE: u32 = 0xFFFF_FFFF;

/// `IDrawable`: something with a size that can be drawn.
pub trait Drawable: Send + Sync {
    /// Width.
    fn width(&self) -> i32;
    /// Height.
    fn height(&self) -> i32;
    /// Draws it with its left top corner at `x`, `y`.
    fn draw(&self, cx: &Context, draw: &mut dyn DrawContext, x: f32, y: f32, context: RenderContext);
}

/// A picture that can be shared.
pub type Picture = Arc<dyn Drawable>;

/// How much of each side of a picture is left out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mask {
    /// Pixels left out at the top.
    pub top: i32,
    /// Pixels left out at the bottom.
    pub bottom: i32,
    /// Pixels left out at the left.
    pub left: i32,
    /// Pixels left out at the right.
    pub right: i32,
}

/// `IDrawableStatic`: a picture that can be drawn in part.
pub trait StaticDrawable: Drawable {
    /// Draws all but what the mask leaves out. The rest stays in its place.
    fn draw_masked(&self, cx: &Context, draw: &mut dyn DrawContext, x: f32, y: f32, mask: Mask);
}

/// `createBlankDrawable`: only room.
#[derive(Clone, Copy, Debug)]
pub struct Blank(pub i32, pub i32);

impl Drawable for Blank {
    fn width(&self) -> i32 {
        self.0
    }
    fn height(&self) -> i32 {
        self.1
    }
    fn draw(&self, _: &Context, _: &mut dyn DrawContext, _: f32, _: f32, _: RenderContext) {}
}
impl StaticDrawable for Blank {
    fn draw_masked(&self, _: &Context, _: &mut dyn DrawContext, _: f32, _: f32, _: Mask) {}
}

/// A picture from `textures/gui/sprites`, such as `mymod:arrow`.
#[derive(Clone, Debug)]
pub struct Sprite {
    name: Arc<str>,
    size: [i32; 2],
    trim: Mask,
}

impl Sprite {
    /// The sprite, with its size in pixels.
    pub fn new(name: &str, width: i32, height: i32) -> Self {
        Self { name: name.into(), size: [width, height], trim: Mask::default() }
    }
    /// Without some pixels at its edges.
    pub fn trim(mut self, left: i32, right: i32, top: i32, bottom: i32) -> Self {
        self.trim = Mask { top, bottom, left, right };
        self
    }
}

impl Drawable for Sprite {
    fn width(&self) -> i32 {
        self.size[0] - self.trim.left - self.trim.right
    }
    fn height(&self) -> i32 {
        self.size[1] - self.trim.top - self.trim.bottom
    }
    fn draw(&self, cx: &Context, draw: &mut dyn DrawContext, x: f32, y: f32, _: RenderContext) {
        self.draw_masked(cx, draw, x, y, Mask::default());
    }
}
impl StaticDrawable for Sprite {
    fn draw_masked(&self, _: &Context, draw: &mut dyn DrawContext, x: f32, y: f32, mask: Mask) {
        let (w, h) = (self.width() - mask.left - mask.right, self.height() - mask.top - mask.bottom);
        if w <= 0 || h <= 0 {
            return;
        }
        let src = [(self.trim.left + mask.left) as f32, (self.trim.top + mask.top) as f32, w as f32, h as f32];
        draw.sprite(&self.name, src, [x + mask.left as f32, y + mask.top as f32, w as f32, h as f32], None);
    }
}

/// `drawableBuilder`: a part of a picture file anywhere in a mod's files.
#[derive(Clone, Debug)]
pub struct Texture {
    id: Identifier,
    uv: [i32; 2],
    size: [i32; 2],
    texture: [i32; 2],
    padding: Mask,
}

impl Texture {
    /// The part of `id` (such as `mymod:textures/gui/page.png`) that starts at `u`, `v`. The file
    /// counts as 256 by 256 until [`texture_size`](Self::texture_size) says otherwise.
    pub fn new(id: Identifier, u: i32, v: i32, width: i32, height: i32) -> Self {
        Self { id, uv: [u, v], size: [width, height], texture: [256, 256], padding: Mask::default() }
    }
    /// The size of the whole file.
    pub fn texture_size(mut self, width: i32, height: i32) -> Self {
        self.texture = [width, height];
        self
    }
    /// Empty room around it.
    pub fn padding(mut self, top: i32, bottom: i32, left: i32, right: i32) -> Self {
        self.padding = Mask { top, bottom, left, right };
        self
    }
    /// Without some pixels at its edges.
    pub fn trim(mut self, top: i32, bottom: i32, left: i32, right: i32) -> Self {
        self.uv = [self.uv[0] + left, self.uv[1] + top];
        self.size = [self.size[0] - left - right, self.size[1] - top - bottom];
        self
    }
}

impl Drawable for Texture {
    fn width(&self) -> i32 {
        self.size[0] + self.padding.left + self.padding.right
    }
    fn height(&self) -> i32 {
        self.size[1] + self.padding.top + self.padding.bottom
    }
    fn draw(&self, cx: &Context, draw: &mut dyn DrawContext, x: f32, y: f32, _: RenderContext) {
        self.draw_masked(cx, draw, x, y, Mask::default());
    }
}
impl StaticDrawable for Texture {
    fn draw_masked(&self, _: &Context, draw: &mut dyn DrawContext, x: f32, y: f32, mask: Mask) {
        let (w, h) = (self.size[0] - mask.left - mask.right, self.size[1] - mask.top - mask.bottom);
        if w <= 0 || h <= 0 {
            return;
        }
        let picture = GuiDraw::Texture {
            id: self.id.clone(),
            x: self.padding.left + mask.left,
            y: self.padding.top + mask.top,
            w,
            h,
            uv: [(self.uv[0] + mask.left) as f32, (self.uv[1] + mask.top) as f32],
            src: [w, h],
            tex: self.texture,
            color: WHITE,
        };
        at(draw, x, y, |draw| {
            let _ = draw.gui_paint(&[picture]);
        });
    }
}

/// `IDrawableAnimated.StartDirection`: the side where an animation begins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartDirection {
    /// From the top down.
    Top,
    /// From the bottom up.
    Bottom,
    /// From left to right.
    Left,
    /// From right to left.
    Right,
}

/// `ITickTimer`: counts from 0 to a number and starts again.
pub trait TickTimer: Send + Sync {
    /// Where it is now.
    fn value(&self) -> i32;
    /// The highest it gets.
    fn max(&self) -> i32;
}

/// `createTickTimer`.
#[derive(Clone, Copy, Debug)]
pub struct Timer {
    ms: u64,
    max: i32,
    down: bool,
    start: Instant,
}

impl Timer {
    /// Goes round once every `ticks` ticks, from 0 to `max` or, with `down`, from `max` to 0.
    pub fn new(ticks: i32, max: i32, down: bool) -> Self {
        Self { ms: ticks.max(1) as u64 * 50, max: max.max(1), down, start: Instant::now() }
    }
    pub(crate) fn at(&self, passed: u64) -> i32 {
        let value = ((passed % self.ms) * (self.max as u64 + 1) / self.ms) as i32;
        if self.down { self.max - value } else { value }
    }
}
impl TickTimer for Timer {
    fn value(&self) -> i32 {
        self.at(self.start.elapsed().as_millis() as u64)
    }
    fn max(&self) -> i32 {
        self.max
    }
}

/// `createAnimatedDrawable`: a picture that fills up or empties, such as the arrow of a furnace.
#[derive(Clone)]
pub struct Animated {
    drawable: Arc<dyn StaticDrawable>,
    timer: Arc<dyn TickTimer>,
    direction: StartDirection,
}

impl Animated {
    /// Fills from `direction` in `ticks` ticks. Inverted, it empties towards it.
    pub fn new(drawable: impl StaticDrawable + 'static, ticks: i32, direction: StartDirection, inverted: bool) -> Self {
        use StartDirection::*;
        let direction = match (inverted, direction) {
            (false, direction) => direction,
            (true, Top) => Bottom,
            (true, Bottom) => Top,
            (true, Left) => Right,
            (true, Right) => Left,
        };
        let max = if matches!(direction, Top | Bottom) { drawable.height() } else { drawable.width() };
        Self { timer: Arc::new(Timer::new(ticks, max, !inverted)), drawable: Arc::new(drawable), direction }
    }
    /// With a timer of the mod's own: its value is how many pixels are left out.
    pub fn with_timer(drawable: impl StaticDrawable + 'static, timer: Arc<dyn TickTimer>, direction: StartDirection) -> Self {
        Self { drawable: Arc::new(drawable), timer, direction }
    }
}

impl Drawable for Animated {
    fn width(&self) -> i32 {
        self.drawable.width()
    }
    fn height(&self) -> i32 {
        self.drawable.height()
    }
    fn draw(&self, cx: &Context, draw: &mut dyn DrawContext, x: f32, y: f32, _: RenderContext) {
        let value = self.timer.value();
        let mask = match self.direction {
            StartDirection::Top => Mask { bottom: value, ..Mask::default() },
            StartDirection::Bottom => Mask { top: value, ..Mask::default() },
            StartDirection::Left => Mask { right: value, ..Mask::default() },
            StartDirection::Right => Mask { left: value, ..Mask::default() },
        };
        self.drawable.draw_masked(cx, draw, x, y, mask);
    }
}

/// Pictures of one size on top of each other.
#[derive(Clone)]
pub struct Combined(pub Vec<Picture>);

impl Drawable for Combined {
    fn width(&self) -> i32 {
        self.0.first().map_or(0, |first| first.width())
    }
    fn height(&self) -> i32 {
        self.0.first().map_or(0, |first| first.height())
    }
    fn draw(&self, cx: &Context, draw: &mut dyn DrawContext, x: f32, y: f32, context: RenderContext) {
        for drawable in &self.0 {
            drawable.draw(cx, draw, x, y, context);
        }
    }
}

/// `createDrawableIngredient`: an item, a fluid or another ingredient as a picture.
#[derive(Clone, Debug)]
pub struct IngredientPicture(pub TypedIngredient);

impl Drawable for IngredientPicture {
    fn width(&self) -> i32 {
        16
    }
    fn height(&self) -> i32 {
        16
    }
    fn draw(&self, cx: &Context, draw: &mut dyn DrawContext, x: f32, y: f32, context: RenderContext) {
        cx.jei.ingredients().draw(cx.host, draw, &self.0, x, y, context);
    }
}

/// A picture of an ingredient, for [`RecipeCategory::icon`](super::RecipeCategory::icon).
pub fn ingredient_picture(ingredient: impl Into<TypedIngredient>) -> Picture {
    Arc::new(IngredientPicture(ingredient.into()))
}

/// Words in the middle of a box.
#[derive(Clone)]
pub struct TextPicture {
    text: Text,
    size: [i32; 2],
    color: u32,
}

impl TextPicture {
    /// The words in a box of this size.
    pub fn new(text: Text, width: i32, height: i32, color: u32) -> Self {
        Self { text, size: [width, height], color }
    }
}

impl Drawable for TextPicture {
    fn width(&self) -> i32 {
        self.size[0]
    }
    fn height(&self) -> i32 {
        self.size[1]
    }
    fn draw(&self, cx: &Context, draw: &mut dyn DrawContext, x: f32, y: f32, _: RenderContext) {
        let width = crate::text::width(cx.host, &self.text);
        let at = [x + (self.size[0] / 2 - width / 2) as f32, y + (self.size[1] / 2 - 3) as f32];
        crate::text::draw(draw, &self.text, at, self.color, true);
    }
}

/// `IScalableDrawable`: a picture for any size, whose corners stay as they are. The mod's
/// `.png.mcmeta` says how, as for Minecraft's own buttons.
#[derive(Clone, Debug)]
pub struct Scalable(Arc<str>);

impl Scalable {
    /// The sprite, such as `mymod:panel`.
    pub fn new(name: &str) -> Self {
        // For these Horizon wants the folder in the name.
        Self(match name.split_once(':') {
            Some((space, path)) if space != "minecraft" => format!("{space}:gui/sprites/{path}").into(),
            _ => format!("gui/sprites/{}", name.trim_start_matches("minecraft:")).into(),
        })
    }
    /// Draws it over a rectangle.
    pub fn draw(&self, draw: &mut dyn DrawContext, rect: super::Rect) {
        self.draw_at(draw, rect.f32());
    }
    /// Draws it over `[x, y, width, height]`.
    pub fn draw_at(&self, draw: &mut dyn DrawContext, rect: [f32; 4]) {
        if rect[2] > 0.0 && rect[3] > 0.0 {
            draw.gui_nine_slice(&self.0, rect, WHITE);
        }
    }
    /// It as a picture of one size.
    pub fn sized(&self, width: i32, height: i32) -> Picture {
        Arc::new(Sized { scalable: self.clone(), size: [width, height] })
    }
}

struct Sized {
    scalable: Scalable,
    size: [i32; 2],
}

impl Drawable for Sized {
    fn width(&self) -> i32 {
        self.size[0]
    }
    fn height(&self) -> i32 {
        self.size[1]
    }
    fn draw(&self, _: &Context, draw: &mut dyn DrawContext, x: f32, y: f32, _: RenderContext) {
        self.scalable.draw_at(draw, [x, y, self.size[0] as f32, self.size[1] as f32]);
    }
}

/// A sprite of `size` pixels, larger or smaller than it is.
pub fn stretched(draw: &mut dyn DrawContext, name: &str, [w, h]: [f32; 2], rect: [f32; 4]) {
    draw.sprite(name, [0.0, 0.0, w, h], rect, None);
}

/// Draws with everything moved by `x`, `y`, and moves back.
pub fn at(draw: &mut dyn DrawContext, x: f32, y: f32, f: impl FnOnce(&mut dyn DrawContext)) {
    draw.translate([x, y]);
    // A mod's drawing may crash. What comes after it must still be in its place.
    let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(draw)));
    draw.translate([-x, -y]);
    if let Err(cause) = done {
        std::panic::resume_unwind(cause);
    }
}

/// Draws `picture` half as big, with its top left at `x`, `y` (`pose.scale(0.5, 0.5)`).
pub fn half(cx: &Context, draw: &mut dyn DrawContext, picture: &dyn Drawable, x: f32, y: f32) {
    at(draw, x, y, |draw| picture.draw(cx, &mut Half(draw), 0.0, 0.0, RenderContext::Icon));
}

/// Everything drawn on it comes out half as big. The game can only move drawings, not shrink them.
struct Half<'a>(&'a mut dyn DrawContext);

fn halved<const N: usize>(values: [f32; N]) -> [f32; N] {
    values.map(|value| value / 2.0)
}

impl DrawContext for Half<'_> {
    fn size(&self) -> [f32; 2] {
        self.0.size().map(|side| side * 2.0)
    }
    fn fill(&mut self, rect: [f32; 4], argb: u32) {
        self.0.fill(halved(rect), argb);
    }
    fn fill_gradient(&mut self, rect: [f32; 4], top: u32, bottom: u32) {
        self.0.fill_gradient(halved(rect), top, bottom);
    }
    fn quad(&mut self, points: [[f32; 2]; 4], argb: u32) {
        self.0.quad(points.map(halved), argb);
    }
    fn sprite(&mut self, name: &str, src: [f32; 4], dst: [f32; 4], tint: Option<u32>) -> bool {
        self.0.sprite(name, src, halved(dst), tint)
    }
    fn gui_nine_slice(&mut self, sprite: &str, rect: [f32; 4], color: u32) {
        self.0.gui_nine_slice(sprite, halved(rect), color);
    }
    fn item(&mut self, item: mod_api::ItemKey, at: [f32; 2], size: f32) -> bool {
        self.0.item(item, halved(at), size / 2.0)
    }
    fn item_stack(&mut self, stack: &mod_api::ItemStack, at: [f32; 2], size: f32) -> bool {
        self.0.item_stack(stack, halved(at), size / 2.0)
    }
    fn gui_draw_item_with(&mut self, stack: &mod_api::ItemStack, at: [f32; 2], _: Option<&str>) {
        self.0.item_stack(stack, halved(at), 8.0);
    }
    fn text(&mut self, text: &str, at: [f32; 2], argb: u32, shadow: bool) {
        self.0.text_scaled(text, halved(at), argb, shadow, 0.5);
    }
    fn text_scaled(&mut self, text: &str, at: [f32; 2], argb: u32, shadow: bool, scale: f32) {
        self.0.text_scaled(text, halved(at), argb, shadow, scale / 2.0);
    }
    fn text_width(&self, text: &str) -> f32 {
        self.0.text_width(text)
    }
    fn fluid(&mut self, fluid: &str, at: [f32; 2], size: f32) {
        self.0.fluid(fluid, halved(at), size / 2.0);
    }
    fn gui_paint(&mut self, draws: &[GuiDraw]) -> Result<(), mod_api::TextFormError> {
        for one in draws {
            let mut one = one.clone();
            match &mut one {
                GuiDraw::Text { text, x, y, color, shadow } => {
                    self.text(&text.plain(), [*x as f32, *y as f32], *color, *shadow);
                    continue;
                }
                GuiDraw::Sprite { x, y, w, h, .. } | GuiDraw::AtlasSprite { x, y, w, h, .. } | GuiDraw::Texture { x, y, w, h, .. } => {
                    (*x, *y, *w, *h) = (*x / 2, *y / 2, *w / 2, *h / 2);
                }
                _ => {}
            }
            self.0.gui_paint(&[one])?;
        }
        Ok(())
    }
    fn push_clip(&mut self, rect: [f32; 4]) -> Result<(), mod_api::GuiClipRefusal> {
        self.0.push_clip(halved(rect))
    }
    fn pop_clip(&mut self) -> Result<(), mod_api::GuiClipRefusal> {
        self.0.pop_clip()
    }
    fn translate(&mut self, by: [f32; 2]) -> bool {
        self.0.translate(halved(by))
    }
}

/// JEI's own pictures (`IGuiHelper`).
pub mod pictures {
    use super::{Animated, Combined, Scalable, Sprite, StartDirection};
    use std::sync::Arc;
    /// `getSlotDrawable`.
    pub fn slot() -> Sprite {
        Sprite::new("jei:slot", 18, 18)
    }
    /// `getOutputSlot`.
    pub fn output_slot() -> Sprite {
        Sprite::new("jei:output_slot", 26, 26)
    }
    /// `getRecipeArrow`.
    pub fn arrow() -> Sprite {
        Sprite::new("jei:recipe_arrow", 22, 16)
    }
    /// `getRecipeArrowFilled`.
    pub fn arrow_filled() -> Sprite {
        Sprite::new("jei:recipe_arrow_filled", 22, 16)
    }
    /// `createAnimatedRecipeArrow`: an empty arrow that fills.
    pub fn arrow_animated(ticks: i32) -> Combined {
        Combined(vec![Arc::new(arrow()), Arc::new(Animated::new(arrow_filled(), ticks, StartDirection::Left, false))])
    }
    /// `getRecipePlusSign`.
    pub fn plus_sign() -> Sprite {
        Sprite::new("jei:recipe_plus_sign", 13, 13)
    }
    /// `getRecipeFlameEmpty`.
    pub fn flame_empty() -> Sprite {
        Sprite::new("jei:icons/flame_empty", 14, 14)
    }
    /// `getRecipeFlameFilled`.
    pub fn flame_filled() -> Sprite {
        Sprite::new("jei:icons/flame", 14, 14)
    }
    /// `createAnimatedRecipeFlame`: a flame that burns down.
    pub fn flame_animated(ticks: i32) -> Combined {
        Combined(vec![Arc::new(flame_empty()), Arc::new(Animated::new(flame_filled(), ticks, StartDirection::Top, true))])
    }
    /// The frame round a recipe.
    pub fn recipe_background() -> Scalable {
        Scalable::new("jei:single_recipe_background_v2")
    }
}
