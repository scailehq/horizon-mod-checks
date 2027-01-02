//! The colour picker (`ColorPickerScreen` of SathLib): a square for how strong and how bright, a rainbow bar, three bars for
//! red, green and blue, and a box to type a colour in. This is only the picker itself; `keys` opens it and gives it the
//! mouse and the keyboard.
use crate::colour;
use mod_api::DrawContext;

/// A rectangle in whole points of the screen: x, y, width and height.
type Rect = [i32; 4];

const PANEL: [i32; 2] = [378, 238];
/// From the panel's left side and top to what is in it.
const INSET: [i32; 2] = [16, 32];
/// Everything in the panel lies in one row this big; a click outside it does nothing.
const ROW: [i32; 2] = [346, 190];
const SQUARE: Rect = [0, 0, 184, 184];
const RAINBOW: Rect = [198, 0, 18, 184];
const PREVIEW: Rect = [230, 0, 82, 82];
const BARS: [Rect; 3] = [[230, 98, 116, 10], [230, 122, 116, 10], [230, 146, 116, 10]];
const BOX: Rect = [230, 172, 116, 18];
/// How big the coloured part of the preview is.
const PREVIEW_FILL: i32 = 72;
/// The height of a line of text.
const LINE: i32 = 9;
/// Two clicks closer together than this many milliseconds are a double click.
const DOUBLE_CLICK: u64 = 250;

const SHADOW: u32 = 0x2400_0000;
const SCRIM: u32 = 0x7A07_090C;
const PITCH: u32 = 0xFF0B_0D10;
const SOOT: u32 = 0xCC08_0B0F;
const CHARCOAL: u32 = 0xD10D_1116;
const ONYX: u32 = 0xF710_1419;
const GRAPHITE: u32 = 0xF71A_1F26;
const SLATE: u32 = 0xFF23_2A33;
const STEEL: u32 = 0xFF46_515F;
const STORM: u32 = 0xFF6A_869F;
const ASH: u32 = 0xFF7F_8A96;
const VEIL: u32 = 0x2200_0000;
const PEARL: u32 = 0xFFD6_DEE7;
const CLOUD: u32 = 0xFFE8_EDF3;
const SNOW: u32 = 0xFFFF_FFFF;

/// What can be clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Square,
    Rainbow,
    /// Red, green or blue.
    Bar(usize),
    Box,
}

impl Part {
    const ALL: [Self; 6] = [Self::Square, Self::Rainbow, Self::Bar(0), Self::Bar(1), Self::Bar(2), Self::Box];

    fn rect(self) -> Rect {
        match self {
            Self::Square => SQUARE,
            Self::Rainbow => RAINBOW,
            Self::Bar(which) => BARS[which],
            Self::Box => BOX,
        }
    }
}

/// `Math.round`.
fn round(value: f32) -> i32 {
    (f64::from(value) + 0.5).floor() as i32
}

/// The box to type in (`HexFieldNode`): its text, where the cursor is, and where the selection began.
#[derive(Default)]
struct Typed {
    text: Vec<char>,
    cursor: usize,
    anchor: usize,
}

impl Typed {
    fn text(&self) -> String {
        self.text.iter().collect()
    }

    fn up_to(&self, end: usize) -> String {
        self.text[..end].iter().collect()
    }

    fn selection(&self) -> std::ops::Range<usize> {
        self.cursor.min(self.anchor)..self.cursor.max(self.anchor)
    }

    /// `setValueSilently`: other text, the cursor after it.
    fn set(&mut self, text: &str) {
        self.text = colour::tidy(text).chars().collect();
        self.cursor = self.text.len();
        self.anchor = self.cursor;
    }

    /// `insertText`: in place of the selection. The cursor always goes to the end.
    fn insert(&mut self, new: &str) {
        let selection = self.selection();
        let after: String = self.text[selection.end..].iter().collect();
        self.set(&(self.up_to(selection.start) + new + &after));
    }

    /// `deleteText`: the selection, else the character before the cursor or after it.
    fn delete(&mut self, before: bool) {
        if self.cursor != self.anchor {
            self.insert("");
            return;
        }
        let at = match before {
            true if self.cursor > 0 => self.cursor - 1,
            false if self.cursor < self.text.len() => self.cursor,
            _ => return,
        };
        self.text.remove(at);
        let left = self.text();
        self.set(&left);
        self.cursor = at.min(self.text.len());
        self.anchor = self.cursor;
    }

    /// `moveCursorTo`.
    fn go(&mut self, to: usize, select: bool) {
        self.cursor = to.min(self.text.len());
        if !select {
            self.anchor = self.cursor;
        }
    }

    fn select_all(&mut self) {
        self.cursor = self.text.len();
        self.anchor = 0;
    }

    /// `highlightedText`: the selection, or everything without one.
    fn copied(&self) -> String {
        if self.cursor == self.anchor { self.text() } else { self.text[self.selection()].iter().collect() }
    }
}

/// What a key means for the box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    All,
    Copy,
    Cut,
    Paste,
}

/// The picker while it is open.
pub struct Picker {
    screen: [i32; 2],
    /// The colour, `0xRRGGBB`.
    rgb: u32,
    hue: f32,
    saturation: f32,
    value: f32,
    typed: Typed,
    /// What was clicked last. Only the box does anything with it.
    focused: Option<Part>,
    /// Whether the box was the one at the last tick.
    was_typing: bool,
    /// What the mouse button went down on.
    pressed: Option<Part>,
    /// When and with which button a part was last clicked.
    clicked: Option<(u64, i32)>,
    /// The colours that were picked and not sent yet.
    picked: Vec<u32>,
}

impl Picker {
    pub fn new(rgb: u32, screen: [f32; 2]) -> Self {
        let mut picker = Self {
            screen: screen.map(|side| side.ceil() as i32),
            rgb: 0,
            hue: 0.0,
            saturation: 0.0,
            value: 0.0,
            typed: Typed::default(),
            focused: None,
            was_typing: false,
            pressed: None,
            clicked: None,
            picked: Vec::new(),
        };
        picker.set_rgb(rgb);
        picker
    }

    /// The colours picked since the last time.
    pub fn take_picked(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.picked)
    }

    /// The window changed: the original builds the screen again, and forgets what was clicked and typed.
    fn resize(&mut self, screen: [f32; 2]) {
        let screen = screen.map(|side| side.ceil() as i32);
        if self.screen != screen {
            self.screen = screen;
            self.focused = None;
            self.pressed = None;
            self.was_typing = false;
            self.typed.set(&colour::hex(self.rgb));
        }
    }

    fn panel(&self) -> Rect {
        let [width, height] = [0, 1].map(|side| PANEL[side].min(self.screen[side]));
        [(self.screen[0] - width) / 2, (self.screen[1] - height) / 2, width, height]
    }

    /// Where a rectangle of the row is on the screen.
    fn on_screen(&self, rect: Rect) -> Rect {
        let [x, y, ..] = self.panel();
        [x + INSET[0] + rect[0], y + INSET[1] + rect[1], rect[2], rect[3]]
    }

    /// `hitTest`: the part under the pointer.
    fn part_at(&self, at: [f32; 2]) -> Option<Part> {
        let inside = |[x, y, width, height]: Rect| {
            at[0] >= x as f32 && at[0] < (x + width) as f32 && at[1] >= y as f32 && at[1] < (y + height) as f32
        };
        let panel = self.panel();
        let row = self.on_screen([0, 0, ROW[0].min((panel[2] - 2 * INSET[0]).max(0)), ROW[1]]);
        if !inside([0, 0, self.screen[0], self.screen[1]]) || !inside(panel) || !inside(row) {
            return None;
        }
        Part::ALL.into_iter().find(|part| inside(self.on_screen(part.rect())))
    }

    fn typing(&self) -> bool {
        self.focused == Some(Part::Box)
    }

    /// `syncHexFieldFromColor`: the box follows the colour, unless somebody types in it.
    fn follow(&mut self) {
        if !self.typing() {
            self.typed.set(&colour::hex(self.rgb));
        }
    }

    /// `setHsv`.
    fn set_hsv(&mut self, hue: f32, saturation: f32, value: f32) {
        [self.hue, self.saturation, self.value] = [hue, saturation, value].map(|part| part.clamp(0.0, 1.0));
        self.rgb = colour::from_hsv(self.hue, self.saturation, self.value) & 0xFF_FFFF;
        self.follow();
    }

    /// `applyRgb`: a grey keeps the hue it had, and red stays at the bottom of the rainbow when it was there.
    fn set_rgb(&mut self, rgb: u32) {
        self.rgb = rgb & 0xFF_FFFF;
        let [hue, saturation, value] = colour::to_hsv(self.rgb);
        self.saturation = saturation;
        self.value = value;
        if saturation > 0.0 && !(hue == 0.0 && self.hue >= 1.0) {
            self.hue = hue;
        }
        self.follow();
    }

    /// `commitHexValue`: what is typed becomes the colour, with zeros behind it when it is too short.
    fn commit(&mut self) {
        let text = self.typed.text();
        let padded = || format!("{text}{}", "0".repeat(7_usize.saturating_sub(text.chars().count())));
        let Some(rgb) = colour::parse(&text).or_else(|| colour::parse(&padded())) else {
            self.follow();
            return;
        };
        self.set_rgb(rgb);
        self.typed.set(&colour::hex(self.rgb));
        self.picked.push(self.rgb);
    }

    /// Once a tick: leaving the box takes what was typed in it.
    pub fn tick(&mut self) {
        if self.was_typing && !self.typing() {
            self.commit();
        }
        self.was_typing = self.typing();
    }

    /// The colour or the cursor follows the pointer.
    fn point(&mut self, part: Part, at: [f32; 2], select: bool, width: &dyn Fn(&str) -> i32) {
        let [x, y, w, h] = self.on_screen(part.rect()).map(f64::from);
        let [mouse_x, mouse_y] = at.map(f64::from);
        match part {
            Part::Square => {
                let saturation = ((mouse_x - x) / (w - 1.0)) as f32;
                let value = 1.0 - ((mouse_y - y) / (h - 1.0)) as f32;
                self.set_hsv(self.hue, saturation, value);
            }
            Part::Rainbow => {
                let hue = ((mouse_y - (y + 1.0)) / (h - 3.0)) as f32;
                self.set_hsv(hue, self.saturation, self.value);
            }
            Part::Bar(which) => {
                let part = ((mouse_x - (x + 1.0)) / (w - 3.0)) as f32;
                let part = round(part.clamp(0.0, 1.0) * 255.0) as u32;
                let shift = 16 - 8 * which;
                self.set_rgb(self.rgb & !(0xFF << shift) | part << shift);
            }
            Part::Box => {
                let to = self.cursor_at(at[0], width);
                self.typed.go(to, select);
            }
        }
    }

    /// `cursorAt`: the place between two characters nearest the pointer.
    fn cursor_at(&self, x: f32, width: &dyn Fn(&str) -> i32) -> usize {
        let from = round(x) - (self.on_screen(BOX)[0] + 4);
        if from <= 0 {
            return 0;
        }
        (0..=self.typed.text.len()).min_by_key(|end| (width(&self.typed.up_to(*end)) - from).abs()).unwrap_or(0)
    }

    /// `mouseClicked`.
    pub fn press(&mut self, button: i32, at: [f32; 2], shift: bool, now: u64, width: &dyn Fn(&str) -> i32) {
        let Some(part) = self.part_at(at) else {
            self.focused = None;
            return;
        };
        if button != 0 {
            return;
        }
        let double = self.clicked.is_some_and(|(then, with)| with == button && now.saturating_sub(then) < DOUBLE_CLICK);
        if part == Part::Box && double {
            self.typed.select_all();
        } else {
            // The box doesn't follow yet when it was being typed in: only after this is something else clicked.
            self.point(part, at, shift, width);
        }
        self.clicked = Some((now, button));
        self.pressed = Some(part);
        self.focused = Some(part);
    }

    /// `mouseDragged`.
    pub fn drag(&mut self, button: i32, at: [f32; 2], width: &dyn Fn(&str) -> i32) {
        if button == 0 && let Some(part) = self.pressed {
            self.point(part, at, true, width);
        }
    }

    /// `mouseReleased`: letting go is what picks the colour.
    pub fn release(&mut self, button: i32, at: [f32; 2], width: &dyn Fn(&str) -> i32) {
        if let Some(part) = self.pressed.take()
            && button == 0
            && part != Part::Box
        {
            self.point(part, at, false, width);
            self.picked.push(self.rgb);
        }
    }

    /// `keyPressed` for the keys that aren't letters. True when the picker closes.
    pub fn key(&mut self, key: &str, shift: bool) -> bool {
        let key = key.strip_prefix("key.keyboard.").unwrap_or(key);
        if !self.typing() {
            return key == "escape";
        }
        let typed = &mut self.typed;
        match key {
            "enter" | "keypad.enter" => self.commit(),
            "escape" => self.focused = None,
            "backspace" => typed.delete(true),
            "delete" => typed.delete(false),
            "left" => typed.go(typed.cursor.saturating_sub(1), shift),
            "right" => typed.go(typed.cursor + 1, shift),
            "home" => typed.go(0, shift),
            "end" => typed.go(typed.text.len(), shift),
            _ => {}
        }
        false
    }

    /// Select everything, copy, cut or paste. Gives back what goes on the clipboard.
    pub fn edit(&mut self, edit: Edit, clipboard: impl FnOnce() -> String) -> Option<String> {
        if !self.typing() {
            return None;
        }
        match edit {
            Edit::All => self.typed.select_all(),
            Edit::Copy => return Some(self.typed.copied()),
            Edit::Cut => {
                let copied = self.typed.copied();
                if self.typed.cursor != self.typed.anchor {
                    self.typed.insert("");
                }
                return Some(copied);
            }
            Edit::Paste => self.typed.insert(&clipboard()),
        }
        None
    }

    /// `charTyped`.
    pub fn character(&mut self, c: char) {
        if self.typing() && (c == '#' || colour::digit(c).is_some()) {
            self.typed.insert(c.encode_utf8(&mut [0; 4]));
        }
    }

    pub fn draw(&mut self, draw: &mut dyn DrawContext, width: &dyn Fn(&str) -> i32) {
        self.resize(draw.size());
        fill(draw, [0, 0, self.screen[0], self.screen[1]], SCRIM);
        let pure = colour::from_hsv(self.hue, 1.0, 1.0);

        let [x, y, w, h] = self.panel();
        let track = (w - 32).max(0);
        fill(draw, [x - 8, y - 8, w + 16, h + 16], SHADOW);
        draw.fill_gradient([x, y, w, h].map(|v| v as f32), GRAPHITE, ONYX);
        fill(draw, [x + 1, y + 1, w - 2, h - 2], CHARCOAL);
        outline(draw, [x, y, w, h], STEEL);
        fill(draw, [x + 16, y + 8, track, 1], SLATE);
        fill(draw, [x + 16, y + 8, round(track as f32 * self.hue).clamp(0, track), 2], pure);
        draw.text("Color Picker", [(x + 16) as f32, (y + 16) as f32], CLOUD, false);

        self.draw_square(draw, pure);
        self.draw_rainbow(draw);

        let [x, y, w, h] = self.on_screen(PREVIEW);
        inset(draw, [x - 2, y - 2, w + 4, h + 4]);
        outline(draw, [x - 1, y - 1, w + 2, h + 2], PITCH);
        let [x, y] = [x + (w - PREVIEW_FILL) / 2, y + (h - PREVIEW_FILL) / 2];
        fill(draw, [x, y, PREVIEW_FILL, PREVIEW_FILL], 0xFF00_0000 | self.rgb);

        for which in 0..BARS.len() {
            self.draw_bar(draw, which);
        }
        self.draw_box(draw, width);
    }

    fn draw_square(&self, draw: &mut dyn DrawContext, pure: u32) {
        let [x, y, w, h] = self.on_screen(SQUARE);
        inset(draw, [x - 2, y - 2, w + 4, h + 4]);
        for column in 0..w {
            let top = colour::lerp(column as f32 / (w - 1) as f32, SNOW, pure);
            draw.fill_gradient([x + column, y, 1, h].map(|v| v as f32), top, 0xFF00_0000);
        }
        outline(draw, [x - 1, y - 1, w + 2, h + 2], PITCH);
        let x = x + round(self.saturation * (w - 1) as f32);
        let y = y + round((1.0 - self.value) * (h - 1) as f32);
        let inner = if self.value > 0.65 && self.saturation < 0.35 { PEARL } else { SNOW };
        outline(draw, [x - 4, y - 4, 9, 9], PEARL);
        outline(draw, [x - 3, y - 3, 7, 7], inner);
    }

    fn draw_rainbow(&self, draw: &mut dyn DrawContext) {
        let [x, y, w, h] = self.on_screen(RAINBOW);
        inset(draw, [x, y, w, h]);
        let rows = h - 2;
        for row in 0..rows {
            let hue = row as f32 / (rows - 1) as f32;
            fill(draw, [x + 1, y + 1 + row, w - 2, 1], colour::from_hsv(hue, 1.0, 1.0));
        }
        outline(draw, [x, y, w, h], PITCH);
        let at = y + 1 + round((rows - 1) as f32 * self.hue);
        fill(draw, [x - 1, at - 1, w + 2, 3], PEARL);
        fill(draw, [x, at, w, 1], SNOW);
    }

    fn draw_bar(&self, draw: &mut dyn DrawContext, which: usize) {
        let [x, y, w, h] = self.on_screen(BARS[which]);
        inset(draw, [x, y, w, h]);
        let shift = 16 - 8 * which;
        let from = 0xFF00_0000 | self.rgb & !(0xFF << shift);
        let columns = w - 2;
        for column in 0..columns {
            let here = colour::lerp(column as f32 / (columns - 1) as f32, from, from | 0xFF << shift);
            fill(draw, [x + 1 + column, y + 1, 1, h - 2], here);
        }
        outline(draw, [x, y, w, h], PITCH);
        let part = (self.rgb >> shift & 0xFF) as f32 / 255.0;
        let at = x + 1 + round((columns - 1) as f32 * part);
        fill(draw, [at - 1, y - 1, 3, h + 2], PEARL);
        fill(draw, [at, y, 1, h], SNOW);
    }

    fn draw_box(&self, draw: &mut dyn DrawContext, width: &dyn Fn(&str) -> i32) {
        let [x, y, w, h] = self.on_screen(BOX);
        inset(draw, [x, y, w, h]);
        outline(draw, [x, y, w, h], if self.typing() { PEARL } else { STEEL });
        let [x, y] = [x + 4, y + (h - LINE) / 2];
        let typed = &self.typed;
        if typed.cursor != typed.anchor && !typed.text.is_empty() {
            let [from, to] = [typed.selection().start, typed.selection().end].map(|end| x + width(&typed.up_to(end)));
            fill(draw, [from, y - 1, to - from, LINE + 2], 0x6600_0000 | STORM & 0xFF_FFFF);
        }
        let at = [x as f32, y as f32];
        if typed.text.is_empty() {
            draw.text("#RRGGBB", at, ASH, false);
        } else {
            draw.text(&typed.text(), at, CLOUD, false);
        }
        if self.typing() {
            fill(draw, [x + width(&typed.up_to(typed.cursor)), y, 1, LINE], SNOW);
        }
    }
}

fn fill(draw: &mut dyn DrawContext, rect: Rect, colour: u32) {
    if rect[2] > 0 && rect[3] > 0 {
        draw.fill(rect.map(|v| v as f32), colour);
    }
}

/// `drawOutline`: the four sides, one point thick.
fn outline(draw: &mut dyn DrawContext, [x, y, w, h]: Rect, colour: u32) {
    fill(draw, [x, y, w, 1], colour);
    fill(draw, [x, y + h - 1, w, 1], colour);
    fill(draw, [x, y, 1, h], colour);
    fill(draw, [x + w - 1, y, 1, h], colour);
}

/// `drawInsetBox`: a dark box, a little darker at the top.
fn inset(draw: &mut dyn DrawContext, [x, y, w, h]: Rect) {
    fill(draw, [x, y, w, h], SOOT);
    draw.fill_gradient([x + 1, y + 1, w - 2, h - 2].map(|v| v as f32), VEIL, 0);
}

#[cfg(test)]
#[path = "picker_tests.rs"]
mod tests;
