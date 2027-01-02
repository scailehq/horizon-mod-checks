//! Drawing tooltips with words and pictures: `JeiTooltip` and Minecraft's `TooltipRenderUtil`.
use crate::api::*;
use crate::text;
use mod_api::{DrawContext, Text, TooltipImage};
use std::sync::Arc;

/// White words, as every tooltip has where the text names no colour.
const TEXT: u32 = WHITE;

/// A picture that belongs to the item itself: what is in a bundle, or what its mod draws.
pub struct ItemImage(pub TooltipImage);

impl TooltipComponent for ItemImage {
    fn size(&self, _: &Context) -> [i32; 2] {
        self.0.size.map(|side| side.ceil() as i32)
    }
    fn draw(&self, cx: &Context, draw: &mut dyn DrawContext, x: f32, y: f32) {
        self.draw_within(cx, draw, x, y, self.size(cx));
    }
    fn draw_within(&self, _: &Context, _: &mut dyn DrawContext, x: f32, y: f32, whole: [i32; 2]) {
        // Only the game can draw it: `game/images.rs`.
        crate::link::add_image((self.0.clone(), [x, y], whole.map(|side| side as f32)));
    }
}

/// A uid as Java writes it: an item alone by its name, and one that its data makes another as a list.
fn uid_words(cx: &Context, uid: &Uid) -> String {
    match uid {
        Uid::Item(item) => item.id(cx.host).to_string(),
        Uid::ItemWith(item, data) => format!("[{}, {data:?}]", item.id(cx.host)),
        Uid::Fluid(fluid) => fluid.id(cx.host).to_string(),
        Uid::FluidWith(fluid, data) => format!("[{}, {data:?}]", fluid.id(cx.host)),
        Uid::Other(name) => name.to_string(),
    }
}

/// `DefaultTooltipPositioner`: right of the mouse, or left of it when there is no room.
pub fn beside_mouse(screen: [i32; 2], mouse: [i32; 2], size: [i32; 2]) -> [i32; 2] {
    let (mut x, mut y) = (mouse[0] + 12, mouse[1] - 12);
    if x + size[0] > screen[0] {
        x = (x - 24 - size[0]).max(4);
    }
    if y + size[1] + 3 > screen[1] {
        y = screen[1] - size[1] - 3;
    }
    [x, y]
}

/// NeoForge's `gatherTooltipComponents`: how wide words may be, when they don't fit beside the mouse.
///
/// assumed: read from NeoForge's `ClientHooks` as known, not yet compared on the screen.
fn room(screen: i32, mouse: i32, widest: i32) -> Option<i32> {
    if mouse + 12 + widest + 4 <= screen || mouse - 16 - widest >= 4 {
        return None;
    }
    Some(if mouse > screen / 2 { mouse - 12 - 8 } else { screen - 16 - mouse })
}

thread_local! {
    static QUIET: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// What shows at the end of this frame, for a mouse at a place.
    static LAST: std::cell::RefCell<Option<(TooltipBuilder, [i32; 2])>> = const { std::cell::RefCell::new(None) };
}
/// `GuiGraphicsExtractor.extractDeferredElements`: draws the tooltip that was asked for in this frame, over everything.
pub fn draw_last(cx: &Context, draw: &mut dyn DrawContext) {
    if let Some((tooltip, mouse)) = LAST.take() {
        tooltip.show_at(cx, draw, mouse, beside_mouse);
    }
}
/// Whether one was asked for in this frame: the first one is the only one that shows.
pub fn has_last() -> bool {
    LAST.with_borrow(Option::is_some)
}
/// Forgets a tooltip of a frame that never came to its end.
pub fn forget_last() {
    LAST.take();
}
/// Draws something without its tooltips, while another one stays: `shouldSuppressExternalTooltip`.
pub fn quietly<T>(quiet: bool, draw: impl FnOnce() -> T) -> T {
    let before = QUIET.replace(quiet);
    let drawn = draw();
    QUIET.set(before);
    drawn
}

impl TooltipBuilder {
    /// `prepareForIngredientTooltip`: adds what goes below, with the name of the mod last.
    pub(crate) fn finish(&mut self, cx: &Context) {
        let Some(ingredient) = self.ingredient.take() else { return };
        self.add_debug_info(cx, &ingredient);
        self.lines.append(&mut self.footer);
        if let Some(name) = cx.jei.mod_names().for_tooltip(cx, &ingredient) {
            self.add(name);
        }
    }
    /// `addDebugInfo`: for people who make mods, with the setting on and F3+H pressed.
    fn add_debug_info(&mut self, cx: &Context, ingredient: &TypedIngredient) {
        if !crate::config::debug().debug.info_tooltips || !cx.host.gui_options().advanced_item_tooltips {
            return;
        }
        let Some(helper) = cx.jei.ingredients().helper(&ingredient.ty()) else { return };
        let json = helper.to_json(cx.host, ingredient).map_or_else(|| "none".to_owned(), |json| json.to_string());
        let lines = [
            String::new(),
            "JEI Debug:".into(),
            format!("• type: {}", ingredient.ty().uid()),
            format!("• has subtypes: {}", helper.has_subtypes(ingredient)),
            format!("• uid: {}", uid_words(cx, &helper.uid(cx.host, ingredient, UidContext::Ingredient))),
            format!("• json: {json}"),
            format!("• extra info: {}", helper.error_info(cx.host, ingredient)),
            String::new(),
        ];
        for line in lines {
            self.add(colored(Text::literal(line), "dark_gray"));
        }
    }
    /// Adds another's lines below this one's own, and above the mod's name.
    pub(crate) fn add_footer(&mut self, other: Self) {
        self.footer.extend(other.lines);
        self.footer.extend(other.footer);
    }
    /// Shows it at the end of the frame for a mouse at `mouse`, unless another one asked first
    /// (`GuiGraphicsExtractor.setTooltipForNextFrame`).
    pub fn show(mut self, cx: &Context, mouse: [i32; 2]) {
        self.finish(cx);
        if !self.lines.is_empty() && !QUIET.get() {
            LAST.with_borrow_mut(|last| {
                last.get_or_insert((self, mouse));
            });
        }
    }
    /// Draws it right away, and somewhere else than beside the mouse. Says where its contents are.
    pub(crate) fn show_at(mut self, cx: &Context, draw: &mut dyn DrawContext, mouse: [i32; 2], position: impl FnOnce([i32; 2], [i32; 2], [i32; 2]) -> [i32; 2]) -> Option<Rect> {
        self.finish(cx);
        if self.lines.is_empty() || QUIET.get() {
            return None;
        }
        let screen = draw.size().map(|side| side as i32);
        let widest = self.texts().map(|line| text::width(cx.host, line)).max().unwrap_or(0);
        let room = room(screen[0], mouse[0], widest);
        let mut parts: Vec<Part> = Vec::new();
        for line in self.lines {
            match line {
                TooltipLine::Component(component) => parts.push(Part::Picture(component)),
                TooltipLine::Text(line) => match room {
                    Some(room) => parts.extend(text::wrap(cx.host, &line, room).into_iter().map(Part::Text)),
                    None => parts.push(Part::Text(line)),
                },
            }
        }
        let sizes: Vec<_> = parts
            .iter()
            .map(|part| match part {
                Part::Text(line) => [text::width(cx.host, line), 10],
                Part::Picture(component) => component.size(cx),
            })
            .collect();
        let size = [sizes.iter().map(|size| size[0]).max()?, sizes.iter().map(|size| size[1]).sum::<i32>() - if sizes.len() == 1 { 2 } else { 0 }];
        let whole = size;
        let [x, y] = position(screen, mouse, size);
        let around = [(x - 12) as f32, (y - 12) as f32, (size[0] + 24) as f32, (size[1] + 24) as f32];
        Scalable::new("tooltip/background").draw_at(draw, around);
        Scalable::new("tooltip/frame").draw_at(draw, around);
        // First all words, then all pictures.
        for pictures in [false, true] {
            let mut top = y;
            for (i, (part, size)) in parts.iter().zip(&sizes).enumerate() {
                match part {
                    Part::Text(line) if !pictures => text::draw(draw, line, [x as f32, top as f32], TEXT, true),
                    Part::Picture(component) if pictures => component.draw_within(cx, draw, x as f32, top as f32, whole),
                    _ => {}
                }
                top += size[1] + if i == 0 { 2 } else { 0 };
            }
        }
        Some(Rect::new(x, y, size[0], size[1]))
    }
}

enum Part {
    Text(Text),
    Picture(Arc<dyn TooltipComponent>),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_on_the_screen() {
        assert_eq!(beside_mouse([200, 100], [10, 50], [50, 8]), [22, 38]);
        assert_eq!(beside_mouse([200, 100], [180, 50], [50, 8]), [118, 38]);
        assert_eq!(beside_mouse([200, 100], [40, 99], [190, 30]), [4, 67]);
    }
    #[test]
    fn long_words_are_wrapped_on_the_side_with_most_room() {
        assert_eq!(room(400, 10, 100), None);
        assert_eq!(room(400, 350, 100), None);
        assert_eq!(room(400, 150, 380), Some(234));
        assert_eq!(room(400, 250, 380), Some(230));
    }
}
