//! What stands beside the mouse, as Java's tooltips.
use super::canvas::{Canvas, Rect, WHITE};
use crate::engine;
use mod_api::{ClientHost, ItemResource, ItemStack, RenderTooltipGatherComponentsEvent, Text, TooltipElement};

/// How wide the text of a button's tooltip can get.
const LINE: i32 = 170;

/// Where it stands: `ClientTooltipPositioner`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    /// `DefaultTooltipPositioner`.
    Mouse([i32; 2]),
    /// `MenuTooltipPositioner`: the mouse is on a button.
    Button { rect: Rect, mouse: [i32; 2] },
    /// `BelowOrAboveWidgetTooltipPositioner`: the keyboard is on a button.
    Under(Rect),
}

impl Place {
    fn find(self, [wide, high]: [i32; 2], screen: [i32; 2]) -> [i32; 2] {
        match self {
            Place::Mouse([x, y]) => {
                let (mut left, mut top) = (x + 12, y - 12);
                if left + wide > screen[0] {
                    left = (left - 24 - wide).max(4);
                }
                if top + high + 3 > screen[1] {
                    top = screen[1] - high - 3;
                }
                [left, top]
            }
            Place::Button { rect: [_, top, _, height], mouse: [x, y] } => {
                let height = height.max(1);
                let away = |at: i32, edge: i32| {
                    let far = (at - edge).abs().min(height) as f32 / height as f32;
                    let start = (height - 3) as f32;
                    (start + far * (5.0 - start) + 0.5).floor() as i32
                };
                let mut left = x + 12;
                if left + wide > screen[0] - 5 {
                    left = (x - 12 - wide).max(9);
                }
                let (y, below) = (y + 3, high + 6);
                if top + height + 3 + away(0, 0) + below <= screen[1] - 5 {
                    [left, y + away(y, top)]
                } else {
                    [left, y - below - away(y, top + height)]
                }
            }
            Place::Under([left, top, width, height]) => {
                let (mut x, mut y) = (left + 3, top + height + 4);
                if y + high + 3 > screen[1] {
                    y = top - high - 4;
                }
                if x + wide > screen[0] {
                    x = (left + width - wide - 3).max(4);
                }
                [x, y]
            }
        }
    }
}

/// Something in a tooltip that isn't a line.
pub trait Picture {
    fn size(&self, canvas: &Canvas<'_>) -> [i32; 2];
    fn draw(&self, canvas: &mut Canvas<'_>, at: [i32; 2]);
}

pub struct Tip {
    lines: Vec<Text>,
    /// It stands under the first line.
    picture: Option<Box<dyn Picture>>,
    place: Place,
    /// It takes the place of another one.
    over: bool,
}

impl Tip {
    pub fn new(lines: Vec<Text>, mouse: [i32; 2]) -> Tip {
        Tip { lines, picture: None, place: Place::Mouse(mouse), over: false }
    }

    /// `Tooltip` of a button.
    pub fn of_button(host: &dyn ClientHost, text: &Text, place: Place) -> Tip {
        Tip { lines: host.text_split(text, LINE).unwrap_or_default(), picture: None, place, over: false }
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty() && self.picture.is_none()
    }

    /// The button that the keyboard is on goes before everything.
    pub fn over_others(self, over: bool) -> Tip {
        Tip { over, ..self }
    }

    pub fn replaces(&self) -> bool {
        self.over
    }

    pub fn draw(self, canvas: &mut Canvas<'_>) {
        let picture = self.picture.map(|picture| (picture.size(canvas), picture));
        let parts = self.lines.len() + usize::from(picture.is_some());
        let mut wide = self.lines.iter().map(|line| canvas.width(line)).max().unwrap_or(0);
        let mut high = self.lines.len() as i32 * 10 - if parts == 1 { 2 } else { 0 };
        if let Some((size, _)) = &picture {
            wide = wide.max(size[0]);
            high += size[1];
        }
        let [x, y] = self.place.find([wide, high], canvas.screen());
        let around = [x - 12, y - 12, wide + 24, high + 24];
        canvas.sprite_named("minecraft:tooltip/background", around, WHITE);
        canvas.sprite_named("minecraft:tooltip/frame", around, WHITE);
        let mut at = y;
        let mut picture = picture;
        for (number, line) in self.lines.iter().enumerate() {
            canvas.text(line, x, at, WHITE, true);
            at += if number == 0 { 12 } else { 10 };
            if number == 0
                && let Some((size, picture)) = picture.take()
            {
                picture.draw(canvas, [x, at]);
                at += size[1];
            }
        }
        if let Some((_, picture)) = picture {
            picture.draw(canvas, [x, at]);
        }
    }
}

/// `ClientHooks.gatherTooltipComponents` of NeoForge: lines that fit on neither side of the mouse are broken.
pub fn gathered(canvas: &Canvas<'_>, lines: Vec<Text>, mouse: [i32; 2]) -> Tip {
    let wide = lines.iter().map(|line| canvas.width(line)).max().unwrap_or(0);
    let Some(most) = room_for(wide, mouse[0], canvas.screen()[0]) else { return Tip::new(lines, mouse) };
    let split = |line: Text| {
        let parts = canvas.host.text_split(&line, most).unwrap_or_default();
        if parts.is_empty() { vec![line] } else { parts }
    };
    Tip::new(lines.into_iter().flat_map(split).collect(), mouse)
}

/// The same for what the game draws itself.
pub fn break_up(host: &dyn ClientHost, event: &mut RenderTooltipGatherComponentsEvent<'_>) {
    let widths = event.elements.iter().map(|element| match element {
        TooltipElement::Text(text, _) => host.text_width(text).unwrap_or(0),
        TooltipElement::Image(_) => 0,
    });
    if let Some(most) = room_for(widths.max().unwrap_or(0), engine::mouse(), event.screen_width) {
        event.max_width = most;
    }
}

/// How wide lines may be, when they have to be broken.
fn room_for(wide: i32, mouse: i32, screen: i32) -> Option<i32> {
    if mouse + 12 + wide + 4 <= screen || mouse - 16 - wide >= 4 {
        return None;
    }
    Some(if mouse > screen / 2 { mouse - 12 - 8 } else { screen - 16 - mouse })
}

/// `Screen.getTooltipFromItem`.
pub fn of_item(host: &dyn ClientHost, stack: &ItemStack) -> Vec<Text> {
    let advanced = host.gui_options().advanced_item_tooltips;
    let lines = ItemResource::of(stack).tooltip(host, advanced, false).unwrap_or_default();
    let text = |line| match line {
        TooltipElement::Text(mut text, color) => {
            // The game keeps a line's colour beside it, red in the lowest byte.
            if color != u32::MAX && text.style.color.is_none() {
                let [red, green, blue, _] = color.to_le_bytes();
                text.style.color = Some(format!("#{red:02X}{green:02X}{blue:02X}"));
            }
            Some(text)
        }
        TooltipElement::Image(_) => None,
    };
    lines.into_iter().filter_map(text).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_lines_are_broken_only_when_no_side_has_room() {
        assert_eq!(room_for(100, 100, 400), None);
        assert_eq!(room_for(300, 390, 400), None);
        assert_eq!(room_for(390, 300, 400), Some(280));
        assert_eq!(room_for(390, 100, 400), Some(284));
    }

    #[test]
    fn a_tooltip_stays_on_the_screen() {
        let screen = [400, 300];
        assert_eq!(Place::Mouse([100, 100]).find([50, 8], screen), [112, 88]);
        assert_eq!(Place::Mouse([380, 295]).find([50, 8], screen), [318, 283]);
        let top = Place::Button { rect: [380, 2, 16, 16], mouse: [385, 10] };
        assert_eq!(top.find([50, 8], screen), [323, 21]);
        let bottom = Place::Button { rect: [100, 280, 16, 16], mouse: [105, 285] };
        assert_eq!(bottom.find([50, 8], screen), [117, 265]);
        assert_eq!(Place::Under([380, 2, 16, 16]).find([50, 8], screen), [343, 22]);
        assert_eq!(Place::Under([100, 280, 16, 16]).find([50, 8], screen), [103, 268]);
    }
}
