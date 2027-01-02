//! The search box: `GuiTextFieldFilter` and `SearchSyntaxHighlighter`.
use super::completion::Completion;
use super::filter::Filter;
use super::words::{Kind, tokenize};
use crate::api::{Context, Rect, Scalable};
use crate::config::get;
use crate::gui::colors::{self, GuiColor};
use crate::input::{Input, Pressed};
use crate::text;
use mod_api::client::widgets::{Outcome, TextField, TextFieldLayout, TextFieldView, WidgetId, Widgets};
use mod_api::{ClientHost, DrawContext, Text};

/// `TextHistory`: what was searched for before, the newest last.
#[derive(Default)]
struct History(Vec<String>);

impl History {
    fn add(&mut self, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }
        self.0.retain(|old| old != text);
        self.0.push(text.into());
        if self.0.len() > 100 {
            self.0.remove(0);
        }
        true
    }
    fn at(&self, text: &str) -> Option<usize> {
        self.0.iter().position(|old| old == text)
    }
    fn previous(&mut self, text: &str) -> Option<String> {
        let at = self.at(text).unwrap_or_else(|| if self.add(text) { self.0.len() - 1 } else { self.0.len() });
        self.0.get(at.checked_sub(1)?).cloned()
    }
    fn next(&self, text: &str) -> Option<String> {
        Some(self.0.get(self.at(text)? + 1).cloned().unwrap_or_default())
    }
}

/// `getColors`: the colour of each character.
fn colors_of(text: &str, nothing_found: bool) -> Vec<u32> {
    const WORD: u32 = 0xFFFF_FFFF;
    const OPERATOR: u32 = 0xFFFF_AA00;
    let chars: Vec<char> = text.chars().collect();
    if nothing_found {
        return vec![0xFFFF_0000; chars.len()];
    }
    let mut colors = vec![WORD; chars.len()];
    let config = get();
    for token in tokenize(text) {
        if token.operator {
            colors[token.start..token.end].fill(OPERATOR);
            continue;
        }
        let mut at = token.start;
        if at < token.end && chars[at] == '-' {
            colors[at] = OPERATOR;
            at += 1;
        }
        if at < token.end && Kind::of_sign(chars[at], &config.search).is_some() {
            colors[at] = 0xFF55_FFFF;
            at += 1;
            if at < token.end && chars[at] != '"' {
                colors[at..token.end].fill(0xFF55_FF55);
            }
        }
    }
    colors
}

/// What of the words shows: `EditBox.displayPos`. Horizon's own text box moves along when the box
/// gets another size, Minecraft's only when the words or the cursor change.
#[derive(Default)]
struct Shown {
    from: usize,
    words: String,
    marks: [usize; 2],
}

impl Shown {
    /// `scrollTo`.
    fn scroll_to(&mut self, at: usize, chars: &[char], room: f32, width: &dyn Fn(&str) -> f32) {
        self.from = self.from.min(chars.len());
        let last = self.from + fitting(&chars[self.from..], room, width);
        let mut from = self.from as i32;
        if at == self.from {
            let backwards: Vec<char> = chars.iter().rev().copied().collect();
            from -= fitting(&backwards, room, width) as i32;
        }
        if at > last {
            from += (at - last) as i32;
        } else if at as i32 <= from {
            from = at as i32;
        }
        self.from = from.clamp(0, chars.len() as i32) as usize;
    }
}
/// `plainSubstrByWidth`: how many of them fit.
fn fitting(chars: &[char], room: f32, width: &dyn Fn(&str) -> f32) -> usize {
    let mut words = String::new();
    chars.iter().take_while(|char| { words.push(**char); width(&words) <= room }).count()
}

/// Draws the words of the game's own text box as Minecraft does, each in its colour: Horizon's has
/// one colour for all.
struct Colored<'a> {
    draw: &'a mut dyn DrawContext,
    colors: Vec<u32>,
    shown: &'a mut Shown,
}

impl Colored<'_> {
    /// The words between two places, with those between `marked` turned around in colour.
    fn words(&mut self, chars: &[char], [from, to]: [usize; 2], x: f32, y: f32) {
        let mut at = from;
        while at < to {
            let color = self.colors[at];
            let next = (at..to).find(|other| self.colors[*other] != color).unwrap_or(to);
            let words = |from: usize, to: usize| chars[from..to].iter().collect::<String>();
            let x = x + self.draw.text_width(&words(from, at));
            text::draw(self.draw, &Text::literal(words(at, next)), [x, y], color, true);
            at = next;
        }
    }
    /// `textHighlight`: everything below it gets the opposite colour, and all the blue there is.
    fn highlight(&mut self, chars: &[char], [from, to]: [usize; 2], x: f32, y: f32, area: [f32; 4]) {
        let opposite = |color: u32| !color | 0xFF00_00FF;
        if self.draw.push_clip(area).is_err() {
            return;
        }
        self.draw.fill(area, 0xFFFF_FFFF);
        for (shadow, moved) in [(true, 1.0), (false, 0.0)] {
            for at in from..to {
                let color = self.colors[at];
                let dark = (color & 0x00FC_FCFC) >> 2;
                let word = |from: usize, to: usize| chars[from..to].iter().collect::<String>();
                let x = x + self.draw.text_width(&word(from, at)) + moved;
                text::draw(self.draw, &Text::literal(word(at, at + 1)), [x, y + moved], opposite(if shadow { dark } else { color }), false);
            }
        }
        let _ = self.draw.pop_clip();
    }
}

impl DrawContext for Colored<'_> {
    /// `EditBox.extractWidgetRenderState`.
    fn widget_text_field(&mut self, view: &TextFieldView) -> TextFieldLayout {
        // The game isn't told of this box, as in Java: otherwise Tab and the arrow keys stop at it, and the mouse changes its shape over it.
        let chars: Vec<char> = view.value.chars().collect();
        let [x, y, room, _] = view.rect;
        let (cursor, marks) = (view.cursor, [view.cursor, view.highlight]);
        if self.shown.words != view.value || self.shown.marks != marks {
            (self.shown.words, self.shown.marks) = (view.value.clone(), marks);
            let draw = &*self.draw;
            for at in marks {
                self.shown.scroll_to(at, &chars, room, &|words| draw.text_width(words));
            }
        }
        let from = self.shown.from.min(chars.len());
        let width = |draw: &dyn DrawContext, a: usize, b: usize| draw.text_width(&chars[a..b].iter().collect::<String>());
        let to = from + fitting(&chars[from..], room, &|words| self.draw.text_width(words));

        self.words(&chars, [from, to], x, y);
        let inside = (from..=to).contains(&cursor);
        let bar = cursor < chars.len() || chars.len() >= view.max_length;
        let caret = match (inside, bar) {
            (false, _) if cursor > from => x + room,
            (false, _) => x,
            // One dot of room comes after the words, also when there are none yet of them all.
            (true, true) if from == to => x - 1.0,
            (true, true) => x + width(self.draw, from, cursor),
            (true, false) if from == to => x,
            (true, false) => x + width(self.draw, from, cursor) + 1.0,
        };
        let marked = view.highlight.clamp(from, to);
        if marked as i32 != cursor as i32 {
            let end = (x + width(self.draw, from, marked) - 1.0).min(x + room);
            let (left, right) = (caret.min(x + room).min(end), caret.min(x + room).max(end));
            self.highlight(&chars, [from, to], x, y, [left, y - 1.0, right - left, 11.0]);
        }
        if view.focused && view.caret_shown && inside {
            if bar {
                self.draw.fill([caret, y - 1.0, 1.0, 11.0], view.text_color);
            } else {
                text::draw(self.draw, &Text::literal("_"), [caret, y], view.text_color, true);
            }
        }
        TextFieldLayout::new(from, (from..=to).map(|at| x + width(self.draw, from, at)).collect())
    }
}

/// The search box.
pub struct SearchBox {
    /// Where it is.
    pub area: Rect,
    widgets: Widgets,
    id: WidgetId,
    /// What it suggests.
    pub completion: Completion,
    history: History,
    shown: Shown,
}

impl Default for SearchBox {
    fn default() -> Self {
        let mut field = TextField::new([0.0; 4], 128);
        field.bordered = false;
        let mut widgets = Widgets::new();
        let id = widgets.add_text_field(field);
        Self { area: Rect::default(), widgets, id, completion: Completion::default(), history: History::default(), shown: Shown::default() }
    }
}

impl SearchBox {
    fn field(&self) -> &TextField {
        self.widgets.text_field(self.id).expect("it was put in when the box was made")
    }
    fn field_mut(&mut self) -> &mut TextField {
        self.widgets.text_field_mut(self.id).expect("it was put in when the box was made")
    }
    /// `updateBounds`.
    pub fn place(&mut self, area: Rect) {
        self.area = area;
        self.field_mut().rect = Rect::new(area.x + 4, area.y + (area.h - 8) / 2, (area.w - 12).max(0), area.h).f32();
    }
    /// What is in it.
    pub fn text(&self) -> &str {
        self.field().value()
    }
    fn cursor(&self) -> usize {
        self.field().edit.cursor
    }
    /// `setValue`.
    pub fn set_text(&mut self, text: &str) {
        if self.text() != text {
            self.field_mut().set_value(text);
        }
    }
    /// Whether it gets what is typed.
    pub fn is_focused(&self) -> bool {
        self.widgets.focused().is_some()
    }
    /// `setFocused`.
    pub fn set_focused(&mut self, host: &dyn ClientHost, focused: bool) {
        if self.is_focused() != focused {
            self.widgets.set_focus(host, focused.then_some(self.id));
            let text = self.text().to_owned();
            self.history.add(&text);
        }
    }
    /// `isMouseOver`.
    pub fn is_over(&self, mouse: [f64; 2]) -> bool {
        self.area.contains(mouse[0], mouse[1])
    }
    /// A click in it: the cursor goes there.
    pub fn click(&mut self, host: &dyn ClientHost, input: &Input) {
        let focused = self.is_focused();
        // All of the box counts, not only the words in it.
        let [x, y, w, h] = self.field().rect;
        let at = [(input.mouse[0] as f32).clamp(x, (x + w - 1.0).max(x)), (input.mouse[1] as f32).clamp(y, (y + h - 1.0).max(y))];
        self.widgets.mouse_pressed(host, at, 0, input.modifiers.bits);
        self.widgets.mouse_released(0);
        self.widgets.set_focus(host, if focused { Some(self.id) } else { None });
        self.set_focused(host, true);
    }
    /// `keyPressed`: the box's own keys. True when it was one.
    pub fn key(&mut self, host: &dyn ClientHost, input: &Input) -> bool {
        let Pressed::Key(key) = &input.pressed else { return false };
        !matches!(self.widgets.key_pressed(host, key, input.modifiers.bits), Outcome::Ignored | Outcome::Submitted(_))
    }
    /// `charTyped`.
    pub fn typed(&mut self, host: &dyn ClientHost, character: char) -> bool {
        self.widgets.char_typed(host, character) != Outcome::Ignored
    }
    /// `getHistory`: an older or a newer search comes back.
    pub fn from_history(&mut self, newer: bool) {
        let text = self.text().to_owned();
        if let Some(text) = if newer { self.history.next(&text) } else { self.history.previous(&text) } {
            self.set_text(&text);
        }
    }

    /// `updateCompletion`.
    pub fn update_completion(&mut self, cx: &Context, filter: &mut Filter, screen: [i32; 2], mouse: [i32; 2]) {
        if !get().search.completion || !self.is_focused() {
            self.completion.close();
            return;
        }
        let (text, cursor) = (self.text().to_owned(), self.cursor());
        self.completion.update(cx, filter, &text, cursor, false);
        self.completion.place(cx, self.area, screen, mouse);
    }
    /// `isCompletionVisible`.
    pub fn suggests(&self) -> bool {
        self.is_focused() && self.completion.is_visible()
    }
    /// `acceptCompletion`.
    pub fn accept(&mut self, cx: &Context, filter: &mut Filter) {
        let (text, cursor) = (self.text().to_owned(), self.cursor());
        if let Some((text, cursor)) = self.completion.accept(cx, filter, &text, cursor) {
            self.set_text(&text);
            self.field_mut().edit.set_cursor(cursor, false);
        }
    }
    /// `closeCompletion`.
    pub fn dismiss(&mut self) {
        let (text, cursor) = (self.text().to_owned(), self.cursor());
        self.completion.dismiss(&text, cursor);
    }

    /// `extractBackgroundRenderState`.
    pub fn draw_background(&self, draw: &mut dyn DrawContext) {
        if !self.area.is_empty() {
            Scalable::new("jei:search_background_v2").draw(draw, self.area);
        }
    }
    /// `extractForegroundRenderState`.
    pub fn draw(&mut self, cx: &Context, draw: &mut dyn DrawContext, mouse: [f64; 2], nothing_found: bool) {
        if self.area.is_empty() {
            return;
        }
        self.field_mut().text_color = colors::get(if nothing_found { GuiColor::SearchError } else { GuiColor::SearchText });
        let message = crate::api::string_of(cx.host, &Text::translate("gui.jei.search", vec![]));
        self.field_mut().message = message;
        let colors = colors_of(self.text(), nothing_found);
        let mut colored = Colored { draw, colors, shown: &mut self.shown };
        if self.widgets.draw(&mut colored, cx.host, mouse.map(|at| at as f32)).is_err() {
            crate::log::error(format_args!("The search box can't be drawn."));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_have_colours() {
        let _turn = crate::testing::settings(|_| {});
        let (white, operator, sign, after) = (0xFFFF_FFFF, 0xFFFF_AA00, 0xFF55_FFFF, 0xFF55_FF55);
        assert_eq!(colors_of("a|-@b", false), [white, operator, operator, sign, after]);
        assert_eq!(colors_of("@\"b\" c", false), [sign, white, white, white, white, white]);
        assert_eq!(colors_of("ab", true), [0xFFFF_0000; 2]);
    }

    /// `EditBox.scrollTo`, with letters of 6 dots.
    #[test]
    fn the_box_moves_along_with_the_cursor() {
        let mut shown = Shown::default();
        let mut go = |words: &str, at: usize, room: f32| {
            shown.scroll_to(at, &words.chars().collect::<Vec<_>>(), room, &|words| words.len() as f32 * 6.0);
            shown.from
        };
        assert_eq!([go("0123456789", 5, 30.0), go("0123456789", 10, 30.0), go("0123456789", 7, 30.0)], [0, 5, 5]);
        // At the first letter that shows, it goes back a whole box; before that, just to the cursor.
        assert_eq!([go("0123456789", 5, 30.0), go("0123456789", 9, 30.0), go("0123456789", 2, 30.0)], [0, 4, 2]);
        assert_eq!(go("01", 2, 30.0), 0);
    }

    /// `TextHistory`.
    #[test]
    fn older_searches_come_back() {
        let mut history = History::default();
        assert_eq!((history.previous(""), history.next("")), (None, None));
        history.add("a");
        history.add("b");
        history.add("a");
        assert_eq!(history.0, ["b", "a"]);
        assert_eq!(history.previous("new"), Some("a".into()));
        assert_eq!(history.next("a"), Some("new".into()));
        assert_eq!(history.next("new"), Some(String::new()));
        assert_eq!(history.previous(""), Some("new".into()));
        assert_eq!(history.previous("b"), None);
    }
}
