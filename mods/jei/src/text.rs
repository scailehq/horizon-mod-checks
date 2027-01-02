//! Words on the screen: measuring, cutting and drawing them as JEI does (`StringUtil`).
use crate::config::Formatting;
use mod_api::text::{TextContent, TextStyle};
use mod_api::{ClientHost, DrawContext, GuiDraw, Text};

/// The height of a line of words (`Font.lineHeight`).
pub const LINE: i32 = 9;

/// How wide `text` is.
pub fn width(host: &dyn ClientHost, text: &Text) -> i32 {
    host.text_width(text).unwrap_or(0)
}

/// Draws `text` with its left top corner at `at`.
pub fn draw(draw: &mut dyn DrawContext, text: &Text, at: [f32; 2], color: u32, shadow: bool) {
    let (x, y) = (at[0].floor(), at[1].floor());
    crate::api::at(draw, at[0] - x, at[1] - y, |draw| {
        let _ = draw.gui_paint(&[GuiDraw::Text { text: text.clone(), x: x as i32, y: y as i32, color, shadow }]);
    });
}

/// A piece of words in one style.
#[derive(Clone, Debug, PartialEq)]
struct Part {
    text: String,
    style: TextStyle,
}

/// What `style` doesn't say comes from `parent` (`Style.applyTo`).
fn inherit(style: &TextStyle, parent: &TextStyle) -> TextStyle {
    let mut out = style.clone();
    out.color = out.color.or_else(|| parent.color.clone());
    out.shadow_color = out.shadow_color.or(parent.shadow_color);
    out.bold = out.bold.or(parent.bold);
    out.italic = out.italic.or(parent.italic);
    out.underlined = out.underlined.or(parent.underlined);
    out.strikethrough = out.strikethrough.or(parent.strikethrough);
    out.obfuscated = out.obfuscated.or(parent.obfuscated);
    out.click = out.click.or_else(|| parent.click.clone());
    out.hover = out.hover.or_else(|| parent.hover.clone());
    out.insertion = out.insertion.or_else(|| parent.insertion.clone());
    out.font = out.font.or_else(|| parent.font.clone());
    out
}

fn collect(text: &Text, parent: &TextStyle, out: &mut Vec<Part>) {
    let style = inherit(&text.style, parent);
    if let TextContent::Literal(value) = &text.content
        && !value.is_empty()
    {
        legacy(value, &style, out);
    }
    for child in &text.children {
        collect(child, &style, out);
    }
}

/// Old codes such as `§9` as styles: they take no room.
fn legacy(value: &str, base: &TextStyle, out: &mut Vec<Part>) {
    let mut style = base.clone();
    let mut text = String::new();
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        let next = if c == '§' { chars.peek().and_then(|code| Formatting::of_code(*code)) } else { None };
        let Some(formatting) = next else {
            text.push(c);
            continue;
        };
        chars.next();
        if !text.is_empty() {
            out.push(Part { text: std::mem::take(&mut text), style: style.clone() });
        }
        style = formatting.map_or_else(TextStyle::default, |formatting| formatting.on(style));
    }
    if !text.is_empty() {
        out.push(Part { text, style });
    }
}

/// `text` with the first `target` in it replaced, in the style that the target had.
pub fn replace_first(host: &dyn ClientHost, text: &Text, target: &str, replacement: &str) -> Option<Text> {
    let line = Line::new(Line::all(host, text).into_iter().flat_map(|line| line.parts).collect());
    let start = line.text.find(target)?;
    let end = start + target.len();
    let old = line.cut(start, end);
    let style = old.parts.first().filter(|first| old.parts.iter().all(|part| part.style == first.style)).map(|part| part.style.clone()).unwrap_or_default();
    let mut out = line.cut(0, start).with(replacement, style);
    out.parts.extend(line.cut(end, line.text.len()).parts);
    Some(Line::new(out.parts).component())
}

/// `Font.split`: the lines of `text` in `room` pixels.
pub fn wrap(host: &dyn ClientHost, text: &Text, room: i32) -> Vec<Text> {
    host.text_split(text, room).unwrap_or_else(|_| vec![text.clone()])
}

/// A line in the player's language, as pieces in one style each.
#[derive(Clone, Debug, PartialEq, Default)]
struct Line {
    parts: Vec<Part>,
    text: String,
}

impl Line {
    fn new(parts: Vec<Part>) -> Self {
        Self { text: parts.iter().map(|part| part.text.as_str()).collect(), parts }
    }
    /// The lines of `text`, cut only where it says so itself.
    fn all(host: &dyn ClientHost, text: &Text) -> Vec<Self> {
        let lines = host.text_split(text, i32::MAX).unwrap_or_else(|_| vec![text.clone()]);
        if lines.is_empty() {
            return vec![Self::default()];
        }
        lines
            .iter()
            .map(|line| {
                let mut parts = Vec::new();
                collect(line, &TextStyle::default(), &mut parts);
                Self::new(parts)
            })
            .collect()
    }
    fn cut(&self, start: usize, end: usize) -> Self {
        let mut offset = 0;
        let mut parts = Vec::new();
        for part in &self.parts {
            let (from, to) = (offset, offset + part.text.len());
            if to > start && from < end && start != end {
                parts.push(Part { text: part.text[start.max(from) - from..end.min(to) - from].to_owned(), style: part.style.clone() });
            }
            offset = to;
        }
        Self::new(parts)
    }
    fn style_at(&self, index: usize) -> TextStyle {
        let mut offset = 0;
        for part in &self.parts {
            offset += part.text.len();
            if index < offset {
                return part.style.clone();
            }
        }
        TextStyle::default()
    }
    fn last_style(&self) -> TextStyle {
        self.parts.last().map(|part| part.style.clone()).unwrap_or_default()
    }
    fn with(mut self, text: &str, style: TextStyle) -> Self {
        self.parts.push(Part { text: text.to_owned(), style });
        Self::new(self.parts)
    }
    fn component(&self) -> Text {
        match self.parts.as_slice() {
            [] => Text::literal(""),
            [part] => Text::literal(part.text.clone()).with_style(part.style.clone()),
            parts => parts.iter().fold(Text::literal(""), |text, part| text.append(Text::literal(part.text.clone()).with_style(part.style.clone()))),
        }
    }
    fn width(&self, host: &dyn ClientHost) -> i32 {
        if self.text.is_empty() { 0 } else { width(host, &self.component()) }
    }
    /// `Font.substrByWidth`: as much from the start as fits.
    fn fitting(&self, host: &dyn ClientHost, start: usize, room: i32) -> usize {
        let mut end = start;
        for (at, c) in self.text[start..].char_indices() {
            let next = start + at + c.len_utf8();
            if self.cut(start, next).width(host) > room {
                break;
            }
            end = next;
        }
        end
    }
}

/// `truncateStringToWidth`: cut off with dots at the end.
fn truncate_line(host: &dyn ClientHost, line: &Line, room: i32) -> Line {
    if room <= 0 {
        return Line::default();
    }
    let dots = Line::default().with("...", TextStyle::default());
    let dots_width = dots.width(host);
    if room <= dots_width {
        return dots.cut(0, dots.fitting(host, 0, room));
    }
    let cut = line.cut(0, line.fitting(host, 0, room - dots_width));
    let style = cut.last_style();
    cut.with("...", style)
}

/// `truncateStringToWidth`: `text` cut off at `room` pixels, with dots at the end.
pub fn truncate(host: &dyn ClientHost, text: &Text, room: i32) -> Text {
    let parts = Line::all(host, text).into_iter().flat_map(|line| line.parts).collect();
    truncate_line(host, &Line::new(parts), room).component()
}

/// Java's `Character.isWhitespace`, a new line not counted. The spaces that never break aren't in it.
fn breaks(c: char) -> bool {
    c != '\n' && !matches!(c, '\u{a0}' | '\u{2007}' | '\u{202f}' | '\u{85}') && (c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c))
}

fn at_spaces(host: &dyn ClientHost, line: &Line, room: i32) -> Vec<Line> {
    let text = &line.text;
    if text.is_empty() {
        return vec![line.clone()];
    }
    let mut out = Vec::new();
    let (mut start, mut space, mut i) = (0, None, 0);
    while let Some(c) = text[i..].chars().next() {
        let next = i + c.len_utf8();
        if breaks(c) {
            space = Some(i);
        }
        if let Some(at) = space
            && line.cut(start, next).width(host) > room
        {
            let end = start + text[start..at].trim_end_matches(breaks).len();
            out.push(line.cut(start, end));
            let after = at + text[at..].chars().next().map_or(0, char::len_utf8);
            start = text.len() - text[after..].trim_start_matches(breaks).len();
            space = None;
            i = start;
            continue;
        }
        i = next;
    }
    out.push(line.cut(start, text.len()));
    out
}

fn hyphenated(host: &dyn ClientHost, line: &Line, room: i32) -> (Vec<Line>, bool) {
    if line.width(host) <= room {
        return (vec![line.clone()], false);
    }
    let hyphen = width(host, &Text::literal("-"));
    if room <= hyphen {
        return (vec![truncate_line(host, line, room)], true);
    }
    let mut out = Vec::new();
    let mut start = 0;
    while start < line.text.len() {
        let rest = line.cut(start, line.text.len());
        if rest.width(host) <= room {
            out.push(rest);
            return (out, false);
        }
        let end = line.fitting(host, start, room - hyphen);
        if end <= start {
            out.push(truncate_line(host, &rest, room));
            return (out, true);
        }
        out.push(line.cut(start, end).with("-", line.style_at(end - 1)));
        start = end;
    }
    (out, false)
}

/// `splitLines`: the lines that `texts` take in `room` pixels, and whether some words were left out.
/// Lines end at spaces; a word that is too long is cut with a hyphen.
pub fn split(host: &dyn ClientHost, texts: &[Text], room: i32, max: usize) -> (Vec<Text>, bool) {
    if texts.is_empty() {
        return (Vec::new(), false);
    }
    if max == 0 {
        return (Vec::new(), true);
    }
    if room <= 0 {
        return (texts.to_vec(), false);
    }
    let done = |lines: Vec<Line>| lines.iter().map(Line::component).collect();
    let mut out: Vec<Line> = Vec::new();
    for line in texts.iter().flat_map(|text| Line::all(host, text)) {
        for wrapped in at_spaces(host, &line, room) {
            let (lines, cut) = hyphenated(host, &wrapped, room);
            for line in lines {
                if out.len() == max {
                    let last = out.pop().unwrap_or_default();
                    out.push(truncate_line(host, &last, room));
                    return (done(out), true);
                }
                out.push(line);
            }
            if cut {
                return (done(out), true);
            }
        }
    }
    (done(out), false)
}
