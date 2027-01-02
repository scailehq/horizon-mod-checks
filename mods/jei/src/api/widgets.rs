//! What a category puts on its recipes besides slots: `IRecipeWidget` and everything that
//! `IRecipeExtrasBuilder` makes.
use super::*;
use crate::config::NavigationVisibility;
use crate::gui::colors::{self, GuiColor};
use crate::gui::scroll::{self, Amount, Scrollbar};
use crate::text;
use mod_api::ClientModifiers;
use mod_api::{DrawContext, SoundPlay, Text};
use std::any::Any;
use std::sync::Arc;

/// A mouse button on a widget (`IJeiUserInput`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Click {
    /// Where, from the left top corner of the widget's area.
    pub mouse: [f64; 2],
    /// 0 is left, 1 right, 2 the wheel.
    pub button: i32,
    /// Shift, control and so on.
    pub modifiers: ClientModifiers,
}

impl Click {
    /// The left button.
    pub fn is_left(&self) -> bool {
        self.button == 0
    }
}

/// Something on a recipe that can be drawn, pointed at and used: `IRecipeWidget`,
/// `ISlottedRecipeWidget`, `IJeiInputHandler` and `IJeiGuiEventListener` in one.
///
/// Slots are passed in: they belong to the recipe. A widget that keeps slots knows their numbers.
#[allow(unused_variables)]
pub trait RecipeWidget: Send + Any {
    /// Its left top corner on the recipe. Every `mouse` below counts from it.
    fn position(&self) -> [i32; 2];
    /// Its place on the recipe. Without one it gets no clicks, and it is asked for a tooltip wherever
    /// the mouse is on the recipe.
    fn area(&self) -> Option<Rect> {
        None
    }
    /// Draws it, with its left top corner at 0, 0.
    fn draw(&mut self, cx: &Context, draw: &mut dyn DrawContext, slots: &mut [RecipeSlot], mouse: [f64; 2]) {}
    /// Adds to the tooltip.
    fn tooltip(&mut self, cx: &Context, tooltip: &mut TooltipBuilder, mouse: [f64; 2]) {}
    /// 20 times a second.
    fn tick(&mut self, cx: &Context) {}
    /// The number of its slot below the mouse.
    fn slot_under_mouse(&mut self, slots: &mut [RecipeSlot], mouse: [f64; 2]) -> Option<usize> {
        None
    }
    /// A mouse button goes down on it. True when it is for this widget: then it gets what follows,
    /// also outside its area, until the button goes up.
    fn pressed(&mut self, cx: &Context, click: Click) -> bool {
        false
    }
    /// The button that went down on it goes up.
    fn released(&mut self, cx: &Context, click: Click) {}
    /// The mouse moves with the button down.
    fn dragged(&mut self, cx: &Context, click: Click, by: [f64; 2]) {}
    /// What went down doesn't count any more, as when the screen closes.
    fn cancelled(&mut self) {}
    /// The wheel turns. True when it is for this widget.
    fn scrolled(&mut self, cx: &Context, mouse: [f64; 2], by: [f64; 2]) -> bool {
        false
    }
    /// A key goes down (`key.keyboard.e`) with the mouse on it. True when it is for this widget.
    fn key(&mut self, cx: &Context, mouse: [f64; 2], key: &str, modifiers: ClientModifiers) -> bool {
        false
    }
    /// The mouse moves over it.
    fn moved(&mut self, cx: &Context, mouse: [f64; 2]) {}
}

/// Something with a size that can be put somewhere (`IPlaceable`).
pub trait Placeable {
    /// Width and height.
    fn size(&self) -> [i32; 2];
    /// Moves its left top corner.
    fn position(&mut self, x: i32, y: i32) -> &mut Self;
    /// Puts it in an area.
    fn place_in(&mut self, area: Rect, horizontal: HorizontalAlignment, vertical: VerticalAlignment) -> &mut Self {
        let [w, h] = self.size();
        self.position(area.x + horizontal.x(area.w, w), area.y + vertical.y(area.h, h))
    }
}

impl Placeable for PlacedPicture {
    fn size(&self) -> [i32; 2] {
        [self.picture.width(), self.picture.height()]
    }
    fn position(&mut self, x: i32, y: i32) -> &mut Self {
        self.at = [x, y];
        self
    }
}

type Say = Box<dyn Fn(&mut TooltipBuilder) + Send>;

/// The place and the tooltip that most widgets have (`AbstractRecipeWidgetBuilder`).
#[derive(Default)]
struct Base {
    at: [i32; 2],
    say: Option<Say>,
}

macro_rules! tooltips {
    ($($widget:ty),*) => { $(impl $widget {
        /// Shows these lines when the mouse is on it.
        pub fn tooltip_text(&mut self, lines: Vec<Text>) -> &mut Self {
            self.tooltip_with(move |tooltip| tooltip.add_all(lines.iter().cloned()))
        }
        /// Makes its tooltip each time.
        pub fn tooltip_with(&mut self, say: impl Fn(&mut TooltipBuilder) + Send + 'static) -> &mut Self {
            self.base.say = Some(Box::new(say));
            self
        }
    })* };
}
tooltips!(PictureWidget, TextWidget, Button);

fn on([w, h]: [i32; 2], mouse: [f64; 2]) -> bool {
    Rect::new(0, 0, w, h).contains(mouse[0], mouse[1])
}

fn area(base: &Base, [w, h]: [i32; 2]) -> Rect {
    Rect::new(base.at[0], base.at[1], w, h)
}

/// `IDrawableWidget`: a picture that can have a tooltip.
pub struct PictureWidget {
    base: Base,
    picture: Picture,
}

impl PictureWidget {
    /// One with this picture.
    pub fn new(picture: Picture) -> Self {
        Self { base: Base::default(), picture }
    }
}

impl Placeable for PictureWidget {
    fn size(&self) -> [i32; 2] {
        [self.picture.width(), self.picture.height()]
    }
    fn position(&mut self, x: i32, y: i32) -> &mut Self {
        self.base.at = [x, y];
        self
    }
}

impl RecipeWidget for PictureWidget {
    fn position(&self) -> [i32; 2] {
        self.base.at
    }
    fn area(&self) -> Option<Rect> {
        Some(area(&self.base, self.size()))
    }
    fn draw(&mut self, cx: &Context, draw: &mut dyn DrawContext, _: &mut [RecipeSlot], _: [f64; 2]) {
        self.picture.draw(cx, draw, 0.0, 0.0, RenderContext::Icon);
    }
    fn tooltip(&mut self, _: &Context, tooltip: &mut TooltipBuilder, mouse: [f64; 2]) {
        if let Some(say) = &self.base.say
            && on(self.size(), mouse)
        {
            say(tooltip);
        }
    }
}

/// `ITextWidget`: words in an area. What doesn't fit is in the tooltip.
pub struct TextWidget {
    base: Base,
    text: Vec<Text>,
    size: [i32; 2],
    horizontal: HorizontalAlignment,
    vertical: VerticalAlignment,
    color: Option<u32>,
    shadow: bool,
    spacing: i32,
    lines: Option<(Vec<Text>, bool)>,
}

impl TextWidget {
    /// Words in an area this wide and high.
    pub fn new(text: Vec<Text>, width: i32, height: i32) -> Self {
        let (horizontal, vertical) = Default::default();
        Self { base: Base::default(), text, size: [width.max(0), height.max(0)], horizontal, vertical, color: None, shadow: false, spacing: 2, lines: None }
    }
    /// Its color, 0xAARRGGBB.
    pub fn color(&mut self, color: u32) -> &mut Self {
        self.color = Some(color);
        self
    }
    /// The room between two lines: 2 when nothing is said.
    pub fn line_spacing(&mut self, spacing: i32) -> &mut Self {
        self.spacing = spacing;
        self.lines = None;
        self
    }
    /// With a shadow.
    pub fn shadow(&mut self, shadow: bool) -> &mut Self {
        self.shadow = shadow;
        self
    }
    /// Where each line begins.
    pub fn align(&mut self, horizontal: HorizontalAlignment) -> &mut Self {
        self.horizontal = horizontal;
        self
    }
    /// Where the lines begin.
    pub fn align_vertical(&mut self, vertical: VerticalAlignment) -> &mut Self {
        self.vertical = vertical;
        self
    }
    fn lines(&mut self, cx: &Context) -> &(Vec<Text>, bool) {
        let [w, h] = self.size;
        let line = text::LINE + self.spacing;
        self.lines.get_or_insert_with(|| {
            let mut most = h / line.max(1);
            if most * line + text::LINE <= h {
                most += 1;
            }
            text::split(cx.host, &self.text, w, most as usize)
        })
    }
}

impl Placeable for TextWidget {
    fn size(&self) -> [i32; 2] {
        self.size
    }
    fn position(&mut self, x: i32, y: i32) -> &mut Self {
        self.base.at = [x, y];
        self
    }
}

impl RecipeWidget for TextWidget {
    fn position(&self) -> [i32; 2] {
        self.base.at
    }
    fn area(&self) -> Option<Rect> {
        Some(area(&self.base, self.size))
    }
    fn draw(&mut self, cx: &Context, draw: &mut dyn DrawContext, _: &mut [RecipeSlot], _: [f64; 2]) {
        let ([w, h], spacing, horizontal, vertical, shadow) = (self.size, self.spacing, self.horizontal, self.vertical, self.shadow);
        let color = self.color.unwrap_or_else(|| colors::get(GuiColor::TextWidget));
        let lines = &self.lines(cx).0;
        let line = text::LINE + spacing;
        let mut y = vertical.y(h, line * lines.len() as i32 - spacing - 1);
        for words in lines {
            text::draw(draw, words, [horizontal.x(w, text::width(cx.host, words)) as f32, y as f32], color, shadow);
            y += line;
        }
        if crate::config::debug().debug.guis {
            draw.fill([0.0, 0.0, w as f32, h as f32], colors::get(GuiColor::DebugWidget));
        }
    }
    fn tooltip(&mut self, cx: &Context, tooltip: &mut TooltipBuilder, mouse: [f64; 2]) {
        if !on(self.size, mouse) {
            return;
        }
        if self.lines(cx).1 {
            tooltip.add_all(self.text.iter().cloned());
        }
        if let Some(say) = &self.base.say {
            say(tooltip);
        }
    }
}

/// The click that Minecraft's own buttons make.
pub(crate) fn click_sound(cx: &Context) {
    let _ = cx.host.play_local_sound(&SoundPlay::ui("minecraft:ui.button.click").with_volume(0.25), 0);
}

/// `getButtonBackground`: the picture of a button.
pub(crate) fn button_background(active: bool, hovered: bool, pressed: bool) -> Scalable {
    Scalable::new(match (active, pressed, hovered) {
        (false, ..) => "jei:button_disabled_v2",
        (_, true, true) => "jei:button_pressed_highlight_v2",
        (_, true, false) => "jei:button_pressed_v2",
        (_, false, true) => "jei:button_highlight_v2",
        (..) => "jei:button_enabled_v2",
    })
}

type Press = Box<dyn FnMut(&Context, &mut Button) + Send>;

/// What is on a button.
enum Face {
    Text(Text),
    Icon(Picture),
}

/// `IButtonWidget`: a button on a recipe.
pub struct Button {
    base: Base,
    size: [i32; 2],
    face: Face,
    active: bool,
    visible: bool,
    held: bool,
    press: Press,
}

impl Button {
    /// A button that does `press`, which gets the button itself, to change what is on it.
    pub fn new(width: i32, height: i32, press: impl FnMut(&Context, &mut Button) + Send + 'static) -> Self {
        assert!(width > 0 && height > 0, "Button width and height must be positive");
        Self { base: Base::default(), size: [width, height], face: Face::Text(Text::literal("")), active: true, visible: true, held: false, press: Box::new(press) }
    }
    /// Words on it.
    pub fn message(&mut self, message: Text) -> &mut Self {
        self.face = Face::Text(message);
        self
    }
    /// A picture on it.
    pub fn icon(&mut self, icon: Picture) -> &mut Self {
        self.face = Face::Icon(icon);
        self
    }
    /// Whether it can be used.
    pub fn active(&mut self, active: bool) -> &mut Self {
        self.active = active;
        self.held &= active;
        self
    }
    /// Whether it is there.
    pub fn visible(&mut self, visible: bool) -> &mut Self {
        self.visible = visible;
        self.held &= visible;
        self
    }
    fn accepts(&self, click: Click) -> bool {
        self.active && self.visible && click.is_left() && on(self.size, click.mouse)
    }
}

impl Placeable for Button {
    fn size(&self) -> [i32; 2] {
        self.size
    }
    fn position(&mut self, x: i32, y: i32) -> &mut Self {
        self.base.at = [x, y];
        self
    }
}

impl RecipeWidget for Button {
    fn position(&self) -> [i32; 2] {
        self.base.at
    }
    fn area(&self) -> Option<Rect> {
        Some(area(&self.base, self.size))
    }
    fn draw(&mut self, cx: &Context, draw: &mut dyn DrawContext, _: &mut [RecipeSlot], mouse: [f64; 2]) {
        if !self.visible {
            return;
        }
        let [w, h] = self.size;
        let hovered = on(self.size, mouse);
        let pressed = self.held && hovered;
        button_background(self.active, hovered, pressed).draw(draw, Rect::new(0, 0, w, h));
        let down = if pressed { 0.5 } else { 0.0 };
        match &self.face {
            Face::Text(message) => {
                let words = if text::width(cx.host, message) > w - 4 { text::truncate(cx.host, message, w - 4) } else { message.clone() };
                let color = if !self.active {
                    0xFFA0_A0A0
                } else if hovered {
                    WHITE
                } else {
                    0xFFE0_E0E0
                };
                let at = [(w - text::width(cx.host, &words)) / 2, (h - text::LINE) / 2 + 1];
                text::draw(draw, &words, [at[0] as f32 + down, at[1] as f32 + down], color, true);
            }
            Face::Icon(icon) => icon.draw(cx, draw, (w - icon.width()) as f32 / 2.0 + down, (h - icon.height()) as f32 / 2.0 + down, RenderContext::Icon),
        }
    }
    fn tooltip(&mut self, cx: &Context, tooltip: &mut TooltipBuilder, mouse: [f64; 2]) {
        if !self.visible || !on(self.size, mouse) {
            return;
        }
        if let Face::Text(message) = &self.face
            && text::width(cx.host, message) > self.size[0] - 4
        {
            tooltip.add(message.clone());
        }
        if let Some(say) = &self.base.say {
            say(tooltip);
        }
    }
    fn pressed(&mut self, _: &Context, click: Click) -> bool {
        self.held = self.accepts(click);
        self.held
    }
    fn released(&mut self, cx: &Context, click: Click) {
        if std::mem::take(&mut self.held) && self.accepts(click) {
            click_sound(cx);
            let mut press = std::mem::replace(&mut self.press, Box::new(|_, _| {}));
            press(cx, self);
            self.press = press;
        }
    }
    fn cancelled(&mut self) {
        self.held = false;
    }
}

/// What a cycle button shows for a value.
enum ValueFace<T> {
    Nothing,
    Text(Box<dyn Fn(&T) -> Text + Send>),
    Icon(Box<dyn Fn(&T) -> Picture + Send>),
}

/// `ICycleButtonWidget`: a button that goes through values; with Shift backwards.
pub struct CycleButton<T> {
    button: Button,
    values: Vec<T>,
    index: usize,
    face: ValueFace<T>,
    changed: Box<dyn FnMut(&Context, &T) + Send>,
}

impl<T: PartialEq + Send + 'static> CycleButton<T> {
    /// One with these values, showing `first`.
    pub fn new(values: Vec<T>, first: &T, width: i32, height: i32, changed: impl FnMut(&Context, &T) + Send + 'static) -> Self {
        assert!(!values.is_empty(), "Cycle buttons require at least one value");
        let mut out = Self { button: Button::new(width, height, |_, _| {}), values, index: 0, face: ValueFace::Nothing, changed: Box::new(changed) };
        out.set_value(first);
        out
    }
    /// Its value now.
    pub fn value(&self) -> &T {
        &self.values[self.index]
    }
    /// Changes its value.
    pub fn set_value(&mut self, value: &T) -> &mut Self {
        self.index = self.values.iter().position(|other| other == value).expect("Value must be one of the cycle button's supplied values");
        self.refresh();
        self
    }
    /// The words for each value.
    pub fn message(&mut self, words: impl Fn(&T) -> Text + Send + 'static) -> &mut Self {
        self.face = ValueFace::Text(Box::new(words));
        self.refresh();
        self
    }
    /// The picture for each value.
    pub fn icon(&mut self, icon: impl Fn(&T) -> Picture + Send + 'static) -> &mut Self {
        self.face = ValueFace::Icon(Box::new(icon));
        self.refresh();
        self
    }
    /// The button itself: its tooltip, and whether it can be used.
    pub fn button(&mut self) -> &mut Button {
        &mut self.button
    }
    fn refresh(&mut self) {
        let face = match &self.face {
            ValueFace::Nothing => return,
            ValueFace::Text(words) => Face::Text(words(self.value())),
            ValueFace::Icon(icon) => Face::Icon(icon(self.value())),
        };
        self.button.face = face;
    }
    fn next(&mut self, backwards: bool) -> bool {
        let count = self.values.len();
        let next = (self.index + if backwards { count - 1 } else { 1 }) % count;
        let changed = self.values[next] != self.values[self.index];
        self.index = next;
        self.refresh();
        changed
    }
}

impl<T: PartialEq + Send + 'static> Placeable for CycleButton<T> {
    fn size(&self) -> [i32; 2] {
        self.button.size
    }
    fn position(&mut self, x: i32, y: i32) -> &mut Self {
        self.button.base.at = [x, y];
        self
    }
}

impl<T: PartialEq + Send + 'static> RecipeWidget for CycleButton<T> {
    fn position(&self) -> [i32; 2] {
        self.button.base.at
    }
    fn area(&self) -> Option<Rect> {
        self.button.area()
    }
    fn draw(&mut self, cx: &Context, draw: &mut dyn DrawContext, slots: &mut [RecipeSlot], mouse: [f64; 2]) {
        self.button.draw(cx, draw, slots, mouse);
    }
    fn tooltip(&mut self, cx: &Context, tooltip: &mut TooltipBuilder, mouse: [f64; 2]) {
        self.button.tooltip(cx, tooltip, mouse);
    }
    fn pressed(&mut self, cx: &Context, click: Click) -> bool {
        self.button.pressed(cx, click)
    }
    fn released(&mut self, cx: &Context, click: Click) {
        if std::mem::take(&mut self.button.held) && self.button.accepts(click) {
            click_sound(cx);
            if self.next(click.modifiers.shift()) {
                (self.changed)(cx, &self.values[self.index]);
            }
        }
    }
    fn cancelled(&mut self) {
        self.button.held = false;
    }
}

/// `ScrollbarVisibility`: when a scroll bar shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ScrollbarVisibility {
    /// As the player set it.
    #[default]
    Default,
    /// Always.
    Enabled,
    /// When there is more than fits.
    AutoHide,
    /// Never. The wheel still works.
    Disabled,
}

/// `AbstractScrollWidget`: what scrolling widgets share. The bar is at the right.
struct Scrolling {
    bar: Scrollbar,
    visibility: ScrollbarVisibility,
    offset: f32,
}

/// The width of the bar and the room before it.
pub(crate) const BAR: i32 = scroll::WIDTH + 2;

impl Scrolling {
    fn new(width: i32, height: i32) -> Self {
        Self { bar: Scrollbar::new(Rect::new(width - scroll::WIDTH, 0, scroll::WIDTH, height)), visibility: ScrollbarVisibility::Default, offset: 0.0 }
    }
    fn is_visible(&self, hidden: i32) -> bool {
        let visibility = match self.visibility {
            ScrollbarVisibility::Default => crate::config::get().lists.navigation_visibility,
            ScrollbarVisibility::Enabled => NavigationVisibility::Enabled,
            ScrollbarVisibility::AutoHide => NavigationVisibility::AutoHide,
            ScrollbarVisibility::Disabled => NavigationVisibility::Disabled,
        };
        match visibility {
            NavigationVisibility::Enabled => true,
            NavigationVisibility::AutoHide => hidden > 0,
            NavigationVisibility::Disabled => false,
        }
    }
    fn draw(&mut self, draw: &mut dyn DrawContext, amount: Amount) {
        if self.is_visible(amount.hidden) {
            self.bar.draw(draw, amount, self.offset);
        } else {
            self.bar.stop();
        }
    }
    fn press(&mut self, click: Click, amount: Amount) -> bool {
        if !self.is_visible(amount.hidden) || !click.is_left() {
            return false;
        }
        let Some(offset) = self.bar.start(click.mouse, amount, self.offset) else { return false };
        self.offset = offset;
        true
    }
    fn drag(&mut self, click: Click, amount: Amount) {
        if !self.is_visible(amount.hidden) || amount.hidden == 0 {
            return self.bar.stop();
        }
        if let Some(offset) = self.bar.drag(click.mouse[1], amount, self.offset) {
            self.offset = offset;
        }
    }
    fn wheel(&mut self, hidden: i32, by: f32) {
        self.offset = if hidden > 0 { (self.offset - by).clamp(0.0, 1.0) } else { 0.0 };
    }
}

/// `DrawableWrappedText`: words as long as they need, `width` wide.
pub struct WrappedText {
    lines: Vec<Text>,
    width: i32,
}

impl WrappedText {
    /// The lines of `text`.
    pub fn new(cx: &Context, text: &[Text], width: i32) -> Self {
        Self { lines: text::split(cx.host, text, width, usize::MAX).0, width }
    }
}

impl Drawable for WrappedText {
    fn width(&self) -> i32 {
        self.width
    }
    fn height(&self) -> i32 {
        (text::LINE + 2) * self.lines.len() as i32 - 2
    }
    fn draw(&self, _: &Context, draw: &mut dyn DrawContext, x: f32, y: f32, _: RenderContext) {
        for (i, line) in self.lines.iter().enumerate() {
            text::draw(draw, line, [x, y + ((text::LINE + 2) * i as i32) as f32], colors::get(GuiColor::ScrollBoxText), false);
        }
    }
}

/// `IScrollBoxWidget`: something high in a box that scrolls.
pub struct ScrollBox {
    area: Rect,
    scrolling: Scrolling,
    contents: Picture,
}

impl ScrollBox {
    /// An empty box.
    pub fn new(area: Rect) -> Self {
        Self { area, scrolling: Scrolling::new(area.w, area.h), contents: Arc::new(Blank(0, 0)) }
    }
    /// How wide and high the part is that isn't the bar.
    pub fn content_size(&self) -> [i32; 2] {
        [(self.area.w - BAR).max(0), self.area.h]
    }
    /// When its bar shows.
    pub fn scrollbar(&mut self, visibility: ScrollbarVisibility) -> &mut Self {
        self.scrolling.visibility = visibility;
        self
    }
    /// What is in it.
    pub fn contents(&mut self, contents: Picture) -> &mut Self {
        self.contents = contents;
        self
    }
    /// Words in it.
    pub fn text(&mut self, cx: &Context, text: &[Text]) -> &mut Self {
        let contents = WrappedText::new(cx, text, self.content_size()[0]);
        self.contents(Arc::new(contents))
    }
    fn amount(&self) -> Amount {
        Amount { visible: self.area.h, hidden: (self.contents.height() - self.area.h).max(0) }
    }
}

impl RecipeWidget for ScrollBox {
    fn position(&self) -> [i32; 2] {
        [self.area.x, self.area.y]
    }
    fn area(&self) -> Option<Rect> {
        Some(self.area)
    }
    fn draw(&mut self, cx: &Context, draw: &mut dyn DrawContext, _: &mut [RecipeSlot], _: [f64; 2]) {
        let amount = self.amount();
        self.scrolling.draw(draw, amount);
        let [w, h] = self.content_size();
        let y = -(amount.hidden as f32 * self.scrolling.offset);
        crate::gui::clipped(draw, Rect::new(0, 0, w, h), |draw| self.contents.draw(cx, draw, 0.0, y, RenderContext::Icon));
    }
    fn pressed(&mut self, _: &Context, click: Click) -> bool {
        self.scrolling.press(click, self.amount())
    }
    fn released(&mut self, _: &Context, _: Click) {
        self.scrolling.bar.stop();
    }
    fn dragged(&mut self, _: &Context, click: Click, _: [f64; 2]) {
        self.scrolling.drag(click, self.amount());
    }
    fn cancelled(&mut self) {
        self.scrolling.bar.stop();
    }
    fn scrolled(&mut self, _: &Context, _: [f64; 2], by: [f64; 2]) -> bool {
        let hidden = self.amount().hidden;
        let input = &crate::config::get().input;
        let distance = if input.smooth_scrolling { input.smooth_scroll_rate } else { 18 };
        self.scrolling.wheel(hidden, if hidden == 0 { 0.0 } else { (by[1] * f64::from(distance) / f64::from(hidden)) as f32 });
        true
    }
}

const SLOT: i32 = 18;

type ShownSlots = Box<dyn FnMut(&Context) -> Vec<usize> + Send>;

/// `IScrollGridWidget`: slots in a grid that scrolls.
pub struct ScrollGrid {
    area: Rect,
    columns: i32,
    rows: i32,
    slots: Vec<usize>,
    now: Option<ShownSlots>,
    scrolling: Scrolling,
    placed: Option<(Rect, HorizontalAlignment, VerticalAlignment)>,
}

impl ScrollGrid {
    pub(crate) fn new(slots: Vec<usize>, columns: i32, rows: i32) -> Self {
        let area = Rect::new(0, 0, columns * SLOT + BAR, rows * SLOT);
        Self { area, columns, rows, slots, now: None, scrolling: Scrolling::new(area.w, area.h), placed: None }
    }
    /// How large a grid is, its bar included.
    pub fn size_of(columns: i32, rows: i32) -> [i32; 2] {
        [columns * SLOT + BAR, rows * SLOT]
    }
    /// When its bar shows.
    pub fn scrollbar(&mut self, visibility: ScrollbarVisibility) -> &mut Self {
        self.scrolling.visibility = visibility;
        self
    }
    /// `setSlots`: says 20 times a second which of the slots show, by their numbers. Only slots that the
    /// grid was made with. The grid goes back to its top when they are others.
    pub fn shows(&mut self, slots: impl FnMut(&Context) -> Vec<usize> + Send + 'static) -> &mut Self {
        self.now = Some(Box::new(slots));
        self
    }
    fn contents(&self) -> Rect {
        Rect::new(0, 0, self.area.w - BAR, self.area.h)
    }
    fn hidden_rows(&self) -> i32 {
        scroll::hidden_rows(self.slots.len() as i32, self.columns, self.rows)
    }
    fn amount(&self) -> Amount {
        let unit = if scroll::smooth() { SLOT } else { 1 };
        Amount { visible: self.rows * unit, hidden: self.hidden_rows() * unit }
    }
    fn place(&self) -> Rect {
        let mut area = self.area;
        if !self.scrolling.is_visible(self.amount().hidden) {
            area.w = (area.w - BAR).max(0);
        }
        match self.placed {
            None => area,
            Some((within, horizontal, vertical)) => area.at(within.x + horizontal.x(within.w, area.w), within.y + vertical.y(within.h, area.h)),
        }
    }
    /// The places in sight: the number of the slot in each, if any, and where it is.
    fn cells(&self) -> (i32, Vec<(Option<usize>, Rect)>) {
        let scrolled = scroll::scrolled(self.hidden_rows(), SLOT, self.scrolling.offset);
        let (first, cut) = (scrolled / SLOT, scrolled % SLOT);
        let rows = self.rows + i32::from(cut > 0);
        let cells = (0..rows * self.columns)
            .map(|i| {
                let place = Rect::new(i % self.columns * SLOT, i / self.columns * SLOT - cut, SLOT, SLOT);
                (self.slots.get((first * self.columns + i) as usize).copied(), place)
            })
            .collect();
        (cut, cells)
    }
    fn is_on(&self, slot: &RecipeSlot, place: Rect, mouse: [f64; 2]) -> bool {
        self.contents().contains(mouse[0], mouse[1]) && (place.contains(mouse[0], mouse[1]) || slot.contains(mouse))
    }
}

impl Placeable for ScrollGrid {
    fn size(&self) -> [i32; 2] {
        [self.place().w, self.area.h]
    }
    fn position(&mut self, x: i32, y: i32) -> &mut Self {
        self.area = self.area.at(x, y);
        self.placed = None;
        self
    }
    fn place_in(&mut self, area: Rect, horizontal: HorizontalAlignment, vertical: VerticalAlignment) -> &mut Self {
        self.placed = Some((area, horizontal, vertical));
        self
    }
}

impl RecipeWidget for ScrollGrid {
    fn tick(&mut self, cx: &Context) {
        if let Some(now) = self.now.as_mut().map(|now| now(cx)).filter(|now| *now != self.slots) {
            self.slots = now;
            self.scrolling.offset = 0.0;
            self.scrolling.bar.stop();
        }
    }
    fn position(&self) -> [i32; 2] {
        let place = self.place();
        [place.x, place.y]
    }
    fn area(&self) -> Option<Rect> {
        Some(self.place())
    }
    fn draw(&mut self, cx: &Context, draw: &mut dyn DrawContext, slots: &mut [RecipeSlot], mouse: [f64; 2]) {
        let amount = self.amount();
        self.scrolling.draw(draw, amount);
        let (cut, cells) = self.cells();
        let mut all = |draw: &mut dyn DrawContext| {
            for (slot, place) in &cells {
                pictures::slot().draw(cx, draw, place.x as f32, place.y as f32, RenderContext::Icon);
                if let Some(slot) = slot.and_then(|slot| slots.get_mut(slot)) {
                    slot.set_position(place.x + 1, place.y + 1);
                    let hovered = self.is_on(slot, *place, mouse);
                    slot.draw(cx, draw, hovered);
                }
            }
        };
        if cut > 0 { crate::gui::clipped(draw, self.contents(), all) } else { all(draw) }
    }
    fn slot_under_mouse(&mut self, slots: &mut [RecipeSlot], mouse: [f64; 2]) -> Option<usize> {
        self.cells().1.into_iter().find_map(|(number, place)| {
            let slot = slots.get_mut(number?)?;
            slot.set_position(place.x + 1, place.y + 1);
            self.is_on(slot, place, mouse).then_some(number?)
        })
    }
    fn pressed(&mut self, _: &Context, click: Click) -> bool {
        self.scrolling.press(click, self.amount())
    }
    fn released(&mut self, _: &Context, _: Click) {
        self.scrolling.bar.stop();
    }
    fn dragged(&mut self, _: &Context, click: Click, _: [f64; 2]) {
        self.scrolling.drag(click, self.amount());
    }
    fn cancelled(&mut self) {
        self.scrolling.bar.stop();
    }
    fn scrolled(&mut self, _: &Context, _: [f64; 2], by: [f64; 2]) -> bool {
        let hidden = self.hidden_rows();
        self.scrolling.wheel(hidden, scroll::wheel(hidden, SLOT, by[1]));
        true
    }
}
