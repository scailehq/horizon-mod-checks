//! What is suggested while the player types in the search box: `SearchCompletionOverlay`.
use super::filter::Filter;
use super::words::{Kind, Token, tokenize};
use crate::api::{Context, Rect, Scalable};
use crate::config::{SearchMode, get};
use crate::text;
use mod_api::{DrawContext, Text};
use std::collections::{HashMap, HashSet};

const LINE: i32 = 11;
const LEAST_ROW: i32 = 14;
const SYMBOLS: i32 = 20;
const PADDING: i32 = 3;
const MARGIN: i32 = 4;
const BATCH: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Of {
    Prefix,
    Operator,
    Found,
}

/// `CompletionCandidate`.
#[derive(Clone, Debug, PartialEq)]
struct Candidate {
    insertion: String,
    name: String,
    /// The translation of what it does.
    description: &'static str,
    of: Of,
}

struct Row {
    y: i32,
    height: i32,
    lines: Vec<Text>,
}

/// What the suggestions are made from.
#[derive(Clone, PartialEq)]
struct Source {
    text: String,
    cursor: usize,
    contents: u64,
    modes: [SearchMode; 7],
}

/// The box with suggestions.
#[derive(Default)]
pub struct Completion {
    candidates: Vec<Candidate>,
    found: HashMap<Kind, Vec<String>>,
    visible: bool,
    selected: usize,
    scroll: usize,
    last: Option<Source>,
    /// For what the limit below was raised.
    limited: Option<Source>,
    limit: usize,
    more: bool,
    dismissed: Option<(String, usize)>,
    mouse: Option<[i32; 2]>,
    area: Option<Rect>,
    rows: Vec<Row>,
}

/// `findTokenBoundary`: the start and the end of the word at the cursor.
fn word_at(tokens: &[Token], cursor: usize) -> (usize, usize) {
    tokens.iter().find(|token| cursor >= token.start && cursor <= token.end).map_or((cursor, cursor), |token| (token.start, token.end))
}

fn cut(text: &str, from: usize, to: usize) -> String {
    text.chars().skip(from).take(to.saturating_sub(from)).collect()
}

/// `extractCurrentToken`.
fn current(tokens: &[Token], text: &str, cursor: usize) -> String {
    if cursor == 0 {
        return String::new();
    }
    let word = cut(text, word_at(tokens, cursor).0, cursor);
    match word.strip_prefix('-') {
        Some(rest) if !rest.is_empty() => rest.into(),
        _ => word,
    }
}

/// `stripMatchingQuotes`, for a word that begins with one.
fn unquoted(word: &str) -> &str {
    let Some(rest) = word.strip_prefix('"') else { return word };
    rest.strip_suffix('"').unwrap_or(rest)
}

/// `hasPredicateBefore`.
fn has_word_before(tokens: &[Token], cursor: usize) -> bool {
    let mut found = false;
    for token in tokens {
        if cursor >= token.start && cursor < token.end {
            return found;
        }
        found |= !token.operator;
    }
    found
}

impl Completion {
    /// `isVisible`.
    pub fn is_visible(&self) -> bool {
        self.visible
    }
    /// `isMouseOver`.
    pub fn is_over(&self, mouse: [f64; 2]) -> bool {
        self.visible && self.area.is_some_and(|area| area.contains(mouse[0], mouse[1]))
    }
    fn hide(&mut self) {
        self.visible = false;
        self.mouse = None;
    }
    /// `close`.
    pub fn close(&mut self) {
        self.hide();
        self.last = None;
        self.dismissed = None;
    }
    /// `dismiss`: not for this text again.
    pub fn dismiss(&mut self, text: &str, cursor: usize) {
        self.hide();
        self.dismissed = Some((text.into(), cursor));
    }

    /// `update`: what fits `text` with the cursor at `cursor`.
    pub fn update(&mut self, cx: &Context, filter: &mut Filter, text: &str, cursor: usize, force: bool) {
        if self.dismissed.as_ref().is_some_and(|(old, at)| old == text && *at == cursor) {
            self.hide();
            return;
        }
        self.dismissed = None;
        if !text.is_empty() && text.trim().is_empty() {
            self.candidates.clear();
            self.hide();
            self.last = None;
            return;
        }
        let search = &get().search;
        let source = Source { text: text.into(), cursor, contents: filter.contents(), modes: Kind::ALL.map(|kind| kind.mode(search)) };
        if self.limited.as_ref() != Some(&source) {
            self.limit = BATCH;
            self.limited = Some(source.clone());
        }
        if !force && self.last.as_ref() == Some(&source) {
            return;
        }
        if self.last.as_ref().is_none_or(|last| last.contents != source.contents) {
            self.found.clear();
        }
        self.last = Some(source);
        let tokens = tokenize(text);
        let word = current(&tokens, text, cursor);
        self.candidates.clear();
        self.more = false;
        let prefixes = |candidates: &mut Vec<Candidate>| {
            let kinds = Kind::ALL.into_iter().filter(|kind| kind.mode(search) != SearchMode::Disabled);
            candidates.extend(kinds.filter_map(|kind| Some((kind, kind.sign()?.to_string()))).filter(|(_, sign)| sign.starts_with(&word)).map(|(kind, sign)| Candidate {
                insertion: sign.clone(),
                name: sign,
                description: kind.description(),
                of: Of::Prefix,
            }));
        };
        let operator = |sign: &str, description| Candidate { insertion: sign.into(), name: sign.into(), description, of: Of::Operator };
        let kind = word.chars().next().and_then(|sign| Kind::of_sign(sign, search));
        if text.is_empty() {
            prefixes(&mut self.candidates);
            self.selected = 0;
        } else if let Some(kind) = kind.filter(|kind| kind.is_suggested()) {
            self.add_found(cx, filter, &[kind], &word);
        } else {
            prefixes(&mut self.candidates);
            if "-".starts_with(&word) {
                self.candidates.push(operator("-", "jei.search.completion.operator.not"));
            }
            if word.is_empty() && has_word_before(&tokens, cursor) {
                self.candidates.push(operator("|", "jei.search.completion.operator.or"));
            }
            if kind.is_none() && !word.is_empty() {
                let kinds: Vec<_> = Kind::ALL.into_iter().filter(|kind| kind.mode(search) == SearchMode::Enabled && kind.is_suggested()).collect();
                self.add_found(cx, filter, &kinds, &word);
            }
        }
        if self.candidates.is_empty() {
            self.hide();
            return;
        }
        self.visible = true;
        if self.selected >= self.candidates.len() {
            self.selected = 0;
        }
    }
    /// `addDynamicCandidates`, and `addNoPrefixDynamicCandidates` for a word without a sign.
    fn add_found(&mut self, cx: &Context, filter: &mut Filter, kinds: &[Kind], word: &str) {
        let sign = kinds.first().and_then(|kind| kind.sign()).filter(|sign| word.starts_with(*sign));
        let rest = sign.map_or(word, |sign| &word[sign.len_utf8()..]);
        let wanted = unquoted(rest).to_lowercase();
        let quote = if rest.starts_with('"') { "\"" } else { "" };
        let mut seen = HashSet::new();
        for &kind in kinds {
            let texts = self.found.entry(kind).or_insert_with(|| filter.suggestions(cx, kind));
            for name in texts.iter().filter(|name| name.to_lowercase().starts_with(&wanted)) {
                let insertion = format!("{}{quote}{name}{quote}", sign.map(String::from).unwrap_or_default());
                // With a sign, what is there already isn't suggested. Without one it is, as in JEI.
                if seen.contains(name) || sign.is_some() && insertion == word {
                    continue;
                }
                if seen.len() >= self.limit {
                    self.more = true;
                    return;
                }
                seen.insert(name.clone());
                self.candidates.push(Candidate { insertion, name: name.clone(), description: kind.description(), of: Of::Found });
            }
        }
    }
    fn load_more(&mut self, cx: &Context, filter: &mut Filter, at: usize) {
        let left = self.candidates.len() as i64 - at as i64 - 1;
        if left > i64::from(get().search.completion_rows) || !self.more {
            return;
        }
        let Some(last) = self.last.clone() else { return };
        self.limit += BATCH;
        self.update(cx, filter, &last.text, last.cursor, true);
    }
    /// `moveSelection`.
    pub fn select(&mut self, cx: &Context, filter: &mut Filter, by: i32) {
        if self.candidates.is_empty() {
            return;
        }
        if by > 0 {
            self.load_more(cx, filter, self.selected + by as usize);
        }
        self.selected = (self.selected as i32 + by).rem_euclid(self.candidates.len() as i32) as usize;
    }
    /// `scroll`.
    pub fn scroll(&mut self, cx: &Context, filter: &mut Filter, by: i32) {
        let rows = self.rows.len() as i32;
        if by == 0 || rows == 0 {
            return;
        }
        if by > 0 {
            self.load_more(cx, filter, (self.scroll as i32 + by + rows - 1) as usize);
        }
        let row = (self.selected as i32 - self.scroll as i32).clamp(0, rows - 1);
        let count = self.candidates.len() as i32;
        self.scroll = (self.scroll as i32 + by).clamp(0, (count - rows).max(0)) as usize;
        self.selected = (self.scroll as i32 + row).min(count - 1).max(0) as usize;
    }
    /// `accept`: the text with what is selected in it, and where the cursor goes.
    pub fn accept(&mut self, cx: &Context, filter: &mut Filter, text: &str, cursor: usize) -> Option<(String, usize)> {
        let candidate = self.candidates.get(self.selected)?.clone();
        let (start, end) = if candidate.of == Of::Operator { (cursor, cursor) } else { word_at(&tokenize(text), cursor) };
        let minus = if candidate.of != Of::Operator && text.chars().nth(start) == Some('-') { "-" } else { "" };
        let insertion = format!("{minus}{}", candidate.insertion);
        let now = format!("{}{insertion}{}", cut(text, 0, start), cut(text, end, usize::MAX));
        let cursor = start + insertion.chars().count();
        if candidate.of == Of::Prefix {
            self.update(cx, filter, &now, cursor, false);
        } else {
            self.dismiss(&now, cursor);
        }
        Some((now, cursor))
    }
    fn row_at(&self, mouse_y: f64) -> Option<usize> {
        let top = self.area?.y + 1;
        self.rows.iter().position(|row| mouse_y >= f64::from(top + row.y) && mouse_y < f64::from(top + row.y + row.height))
    }
    /// `handleMouseClicked`: selects what is under the mouse. False when nothing is.
    pub fn select_at(&mut self, mouse: [f64; 2]) -> bool {
        let row = if self.is_over(mouse) { self.row_at(mouse[1]) } else { None };
        if let Some(row) = row {
            self.selected = self.scroll + row;
        }
        row.is_some()
    }

    fn make_rows(&mut self, cx: &Context, count: usize, room: i32) -> i32 {
        let mut y = 0;
        self.rows.clear();
        for candidate in self.candidates.iter().skip(self.scroll).take(count) {
            let lines = if candidate.of == Of::Found {
                Vec::new()
            } else {
                let description = Text::translate(candidate.description, vec![]);
                if room <= 0 { vec![description] } else { text::wrap(cx.host, &description, room) }
            };
            let height = LEAST_ROW.max(if candidate.of == Of::Found { 0 } else { lines.len() as i32 * LINE + 2 });
            self.rows.push(Row { y, height, lines });
            y += height;
        }
        y
    }
    fn width(&self, cx: &Context, field: i32, screen: i32) -> i32 {
        let most = if self.candidates.iter().any(|candidate| candidate.of == Of::Found) { 320 } else { 200 };
        let row = |candidate: &Candidate| {
            let description = if candidate.of == Of::Found { 0 } else { text::width(cx.host, &Text::translate(candidate.description, vec![])) };
            PADDING * 3 + text::width(cx.host, &Text::literal(&candidate.name)).max(SYMBOLS) + description
        };
        self.candidates.iter().map(row).fold(field, i32::max).min(most.min((screen - MARGIN * 2).max(0)))
    }
    /// `updateLayout`: puts it above the search box, or below when there is no room.
    pub fn place(&mut self, cx: &Context, field: Rect, screen: [i32; 2], mouse: [i32; 2]) {
        self.area = None;
        if !self.visible || self.candidates.is_empty() {
            self.rows.clear();
            return;
        }
        let width = self.width(cx, field.w, screen[0]);
        let room = width - PADDING * 3 - SYMBOLS;
        let highest = (field.y - MARGIN).max(screen[1] - field.bottom() - MARGIN);
        let count = get().search.completion_rows.min((highest - 2) / LEAST_ROW).min(self.candidates.len() as i32);
        if count <= 0 {
            self.rows.clear();
            return;
        }
        let count = count as usize;
        self.scroll = self.scroll.min(self.candidates.len() - count);
        self.scroll = self.scroll.min(self.selected).max((self.selected + 1).saturating_sub(count));
        let mut height = self.make_rows(cx, count, room) + 2;
        let mut x = field.x;
        if x + width > screen[0] - MARGIN {
            x = screen[0] - width - MARGIN;
        }
        x = x.max(MARGIN);
        let mut y = field.y - height;
        if y < 0 {
            y = field.bottom();
            if y + height > screen[1] - MARGIN {
                let fit = (screen[1] - MARGIN - y - 2) / LEAST_ROW;
                if fit <= 0 {
                    self.rows.clear();
                    return;
                }
                height = self.make_rows(cx, count.min(fit as usize), room) + 2;
            }
        }
        self.area = Some(Rect::new(x, y, width, height));
        let moved = self.mouse.replace(mouse) != Some(mouse);
        let at = mouse.map(f64::from);
        if moved && self.is_over(at) {
            self.select_at(at);
        }
    }
    /// `draw`.
    pub fn draw(&self, cx: &Context, draw: &mut dyn DrawContext) {
        let Some(area) = self.area.filter(|_| self.visible) else { return };
        Scalable::new("jei:completion_overlay_background").draw(draw, area);
        for (at, (candidate, row)) in self.candidates.iter().skip(self.scroll).zip(&self.rows).enumerate() {
            let y = area.y + 1 + row.y;
            if self.scroll + at == self.selected {
                draw.fill(Rect::new(area.x + 1, y, area.w - 2, row.height).f32(), 0xFF40_40A0);
            }
            let mut name = candidate.name.clone();
            while !name.is_empty() && text::width(cx.host, &Text::literal(&name)) > area.w - PADDING * 2 {
                name.pop();
            }
            let color = if candidate.of == Of::Found { 0xFF80_FF80 } else { 0xFFFF_FF00 };
            text::draw(draw, &Text::literal(&name), [(area.x + PADDING) as f32, (y + (row.height - LINE) / 2 + 1) as f32], color, true);
            for (at, line) in row.lines.iter().enumerate() {
                let x = area.right() - PADDING - text::width(cx.host, line);
                let y = y + (row.height - row.lines.len() as i32 * LINE) / 2 + 1 + at as i32 * LINE;
                text::draw(draw, line, [x as f32, y as f32], 0xFFAA_AAAA, true);
            }
        }
        let (all, shown) = (self.candidates.len(), self.rows.len());
        if all > shown {
            let bar = Rect::new(area.right() - 3, area.y + 1, 2, area.h - 2);
            draw.fill(bar.f32(), 0xFF40_4040);
            let height = LEAST_ROW.max((f64::from(bar.h) * shown as f64 / all as f64) as i32);
            let down = (f64::from(bar.h - height) * (self.scroll as f64 / (all - shown) as f64)) as i32;
            draw.fill(Rect::new(bar.x, bar.y + down, 2, height).f32(), 0xFF80_8080);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Player, jei, settings, word};
    use crate::list::filter::Orders;

    #[test]
    fn suggests_what_fits_and_puts_it_in() {
        let _turn = settings(|config| {
            config.search.completion = true;
            config.search.mod_name = SearchMode::RequirePrefix;
        });
        let jei = jei();
        jei.ingredients().add_extra(&Player, vec![word("red bed"), word("red wool"), word("blue wool")]);
        let cx = Context { host: &Player, jei: &jei };
        let mut filter = Filter::new(&cx, Orders::test());
        let mut box_ = Completion::default();
        let names = |box_: &Completion| box_.candidates.iter().map(|candidate| candidate.name.clone()).collect::<Vec<_>>();
        box_.update(&cx, &mut filter, "", 0, false);
        assert!(names(&box_).contains(&"@".into()) && !names(&box_).contains(&"-".into()));
        box_.update(&cx, &mut filter, "red", 3, false);
        assert_eq!(names(&box_), ["red bed", "red wool"]);
        box_.select(&cx, &mut filter, -1);
        assert_eq!(box_.accept(&cx, &mut filter, "red", 3), Some(("red wool".into(), 8)));
        assert!(!box_.is_visible());
        box_.update(&cx, &mut filter, "red wool", 8, false);
        assert!(!box_.is_visible());
        // Behind a word: every sign, and "or".
        box_.update(&cx, &mut filter, "red ", 4, false);
        assert_eq!(names(&box_).last().unwrap(), "|");
        // In quotes, and what isn't wanted.
        box_.update(&cx, &mut filter, "-\"bl", 4, false);
        assert_eq!(names(&box_), ["blue wool"]);
        assert_eq!(box_.accept(&cx, &mut filter, "-\"bl", 4), Some(("-\"blue wool\"".into(), 12)));
        box_.update(&cx, &mut filter, "zzz", 3, false);
        assert!(!box_.is_visible());
    }

    #[test]
    fn goes_above_the_box_or_below_it() {
        let _turn = settings(|config| {
            config.search.completion_rows = 3;
            (config.search.color, config.search.tooltip, config.search.identifier) = (SearchMode::Enabled, SearchMode::Enabled, SearchMode::Enabled);
        });
        let jei = jei();
        let cx = Context { host: &Player, jei: &jei };
        let mut filter = Filter::new(&cx, Orders::test());
        let mut box_ = Completion::default();
        box_.update(&cx, &mut filter, "", 0, false);
        box_.place(&cx, Rect::new(300, 200, 90, 20), [400, 240], [0, 0]);
        let area = box_.area.unwrap();
        assert_eq!((area.bottom(), area.right(), box_.rows.len()), (200, 396, 3));
        box_.scroll(&cx, &mut filter, 1);
        assert_eq!((box_.scroll, box_.selected), (1, 1));
        box_.place(&cx, Rect::new(2, 10, 90, 20), [400, 240], [0, 0]);
        let area = box_.area.unwrap();
        assert_eq!((area.x, area.y), (4, 30));
        // The mouse picks a row once it moves.
        box_.place(&cx, Rect::new(2, 10, 90, 20), [400, 240], [10, area.bottom() - 3]);
        assert_eq!(box_.selected, 3);
    }
}
