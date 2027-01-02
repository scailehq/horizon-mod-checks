//! The books that are lists: a book or a category as an index, search, bookmarks and what is newly unlocked.
//! `BookPaginatedListScreen` and what comes from it.
use super::tip;
use super::canvas::{Canvas, Rect};
use super::{clipboard, links};
use super::node::Node;
use super::room::{Dressed, Go, List, Room, word};
use super::side;
use super::widget::{Clicked, Look, Paint, Press, Way, Widget, Widgets};
use super::words::{Block, in_index};
use crate::i18n;
use crate::looks;
use crate::marks::Address;
use crate::model::{Book, Entry, EntryKind, Locked, Words};
use mod_api::client::widgets::{EditKey, TextEdit};
use mod_api::text::TextStyle;
use mod_api::{ClientHost, Text};
use std::cmp::Reverse;

pub const WIDE: i32 = 272;
/// `FULL_HEIGHT`. The picture of the book is a little less high.
pub const HIGH: i32 = 180;
const PICTURE: i32 = 178;
const TOP: i32 = 15;
const LEFT_PAGE: i32 = 12;
const RIGHT_PAGE: i32 = 141;
const PAGE: i32 = 124;
/// `CLICK_SAFETY_MARGIN`.
const MARGIN: f32 = 20.0;
const FIRST: usize = 9;
const OTHERS: usize = 11;
/// Where the description or the explanation stands.
const INFO: Rect = [LEFT_PAGE, TOP + 22, PAGE, 155 - (TOP + 22)];
/// `searchField`, counted from the book.
const FIELD: Rect = [160, 170, 90, 12];

pub enum What {
    Book,
    /// `on_node` when the book itself has a frame with buttons, `BookCategoryIndexOnNodeScreen`.
    Category { id: String, on_node: bool },
    Search(TextEdit),
    Bookmarks,
    Unlocked,
}

/// One line of the list.
#[derive(Clone, Debug, PartialEq)]
enum Row {
    Category(String),
    Entry(String),
    Place(Address),
}

pub struct Index {
    pub on: Dressed,
    pub widgets: Widgets,
    pub what: What,
    /// `openPagesIndex`: which two pages are open.
    pub open: i32,
    /// How many times two pages there are.
    count: i32,
    all: Vec<Row>,
    shown: Vec<Row>,
    /// `infoText`.
    info: Words,
    at: [i32; 2],
}

/// `isClickOutsideEntry`.
pub fn is_outside([left, top]: [i32; 2], wide: i32, more: f32, mouse: [f32; 2]) -> bool {
    let (left, top) = (left as f32, top as f32);
    mouse[0] < left - MARGIN
        || mouse[0] > left + wide as f32 + MARGIN + more
        || mouse[1] < top - MARGIN
        || mouse[1] > top + HIGH as f32 + MARGIN
}

/// The arrows and the cross of a book, `initNavigationButtons`.
pub fn navigation(widgets: &mut Widgets, [left, top]: [i32; 2], wide: i32, exit: bool) {
    let y = top + HIGH - 6;
    let arrow = |left, x, art, name| Widget::simple(Press::Flip { left }, [x, y, 18, 10], art, name, name);
    widgets.add(arrow(true, left - 4, looks::PREVIOUS_PAGE, i18n::BUTTON_PREVIOUS));
    widgets.add(arrow(false, left + wide - 14, looks::NEXT_PAGE, i18n::BUTTON_NEXT));
    if exit {
        let rect = [left + wide - 10, top - 2, 12, 12];
        widgets.add(Widget::simple(Press::Exit, rect, looks::EXIT, i18n::BUTTON_EXIT, i18n::BUTTON_EXIT));
    }
}

/// How a name is sorted: as Java compares texts.
fn sorted_by(host: &dyn ClientHost, name: &str) -> Vec<u16> {
    host.translate(name).unwrap_or_else(|| name.to_owned()).encode_utf16().collect()
}

/// `matchesQuery` of an entry. The original looks for its name before it is translated.
fn fits(entry: &Entry, query: &str, say: &dyn Fn(&Text) -> String, name: &dyn Fn(&mod_api::ItemStack) -> String) -> bool {
    if entry.name.to_lowercase().contains(query) {
        return true;
    }
    let EntryKind::Content { pages, tabs, .. } = &entry.kind else { return false };
    let mut all = pages.iter().map(|page| &**page).chain(tabs.iter().map(|tab| &*tab.page));
    all.any(|page| page.matches(query, say, name))
}

/// The number of the first line on two open pages.
fn start(open: i32) -> usize {
    if open <= 0 { 0 } else { FIRST + OTHERS * 2 * (open as usize - 1) }
}

/// How many times two pages a list needs.
fn needed(lines: usize) -> i32 {
    1 + lines.saturating_sub(FIRST).div_ceil(OTHERS * 2) as i32
}

impl Index {
    /// `isPauseScreen` of a list over the book: only the search lets the game go on.
    pub fn pauses(&self) -> bool {
        !matches!(self.what, What::Search(_))
    }

    pub fn new(on: Dressed, what: What, open: i32) -> Index {
        Index {
            on,
            widgets: Widgets::default(),
            what,
            open,
            count: 1,
            all: Vec::new(),
            shown: Vec::new(),
            info: Words::default(),
            at: [0; 2],
        }
    }

    pub fn list(on: Dressed, list: List) -> Index {
        let what = match list {
            List::Search => What::Search(TextEdit::new(32)),
            List::Bookmarks => What::Bookmarks,
            List::Unlocked => What::Unlocked,
        };
        Index::new(on, what, 0)
    }

    fn book(&self) -> &Book {
        &self.on.book
    }

    /// `getTitle`.
    pub fn title(&self) -> Text {
        word(match &self.what {
            What::Book => &self.on.book.name,
            What::Category { id, .. } => self.on.book.category(id).map_or("", |category| &category.name),
            What::Search(_) => i18n::SEARCH_SCREEN_TITLE,
            What::Bookmarks => i18n::BOOKMARKS_SCREEN_TITLE,
            What::Unlocked => i18n::RECENTLY_UNLOCKED_SCREEN_TITLE,
        })
    }

    /// The text on the left page, and whether a theme moves it.
    fn left(&self) -> (&Words, bool) {
        match &self.what {
            What::Book => (&self.on.book.description, true),
            What::Category { id, .. } => match self.on.book.category(id) {
                Some(category) => (&category.description, true),
                None => (&self.info, true),
            },
            _ => (&self.info, false),
        }
    }

    /// `!fillLeftPageOnFirstPage`: the lists that open over a book always have a text there.
    fn has_description(&self, room: &Room<'_>) -> bool {
        match self.what {
            What::Book | What::Category { .. } => !self.left().0.is_empty(&|text| say(room.host, text)),
            _ => true,
        }
    }

    /// `init`.
    pub fn build(&mut self, room: &Room<'_>) {
        self.at = [(room.size[0] - WIDE) / 2, (room.size[1] - PICTURE) / 2];
        self.widgets.clear();
        let exit = !matches!(self.what, What::Category { on_node: true, .. });
        navigation(&mut self.widgets, self.at, WIDE, exit);
        let info = match self.what {
            What::Search(_) => i18n::SEARCH_INFO_TEXT,
            What::Bookmarks => i18n::BOOKMARKS_INFO_TEXT,
            What::Unlocked => i18n::RECENTLY_UNLOCKED_INFO_TEXT,
            _ => "",
        };
        if !info.is_empty() && self.info == Words::default() {
            self.info = (room.write)(self.book(), info);
        }
        if let What::Search(field) = &mut self.what {
            // The field is made again, and is empty then.
            *field = TextEdit::new(32);
        }
        self.all = self.rows(room);
        self.fill(room);
        if matches!(self.what, What::Book) {
            let [left, top] = self.at;
            let on = self.on.clone();
            side::all(&mut self.widgets, &on, [left + WIDE, top + HIGH - 30], top + TOP, 0);
        }
    }

    /// `computeAllEntries`.
    fn rows(&self, room: &Room<'_>) -> Vec<Row> {
        let book = self.book();
        let eyes = room.eyes(book);
        let opens = |entry: &Entry| {
            let category = book.category(&entry.category);
            category.is_some_and(|category| eyes.sees_category(category)) && eyes.sees_entry(entry)
        };
        let row = |entry: &Entry| Row::Entry(entry.id.clone());
        match &self.what {
            What::Book => {
                let shows = |category: &&crate::model::Category| {
                    eyes.sees_category(category) || book.locked_display(category) == Locked::ShowAsLocked
                };
                let mut all: Vec<_> = book.categories.iter().filter(shows).collect();
                all.sort_by_cached_key(|category| (category.sort, sorted_by(room.host, &category.name)));
                all.into_iter().map(|category| Row::Category(category.id.clone())).collect()
            }
            What::Category { id, .. } => {
                let Some(category) = book.category(id) else { return Vec::new() };
                let mut all: Vec<_> = book.entries_of(category).filter(|entry| opens(entry)).collect();
                all.sort_by_cached_key(|entry| (entry.sort, sorted_by(room.host, &entry.name)));
                all.into_iter().map(|entry| row(entry)).collect()
            }
            What::Search(_) => {
                let mut all: Vec<_> = book.entries_in_order().into_iter().filter(|entry| opens(entry)).collect();
                all.sort_by_cached_key(|entry| sorted_by(room.host, &entry.name));
                all.into_iter().map(|entry| row(entry)).collect()
            }
            What::Bookmarks => {
                let mark = room.marks.books.get(&book.id);
                let all = mark.map(|mark| mark.bookmarks.clone()).unwrap_or_default();
                // In the original one of an entry that is gone hides itself and all that follow, with an error in the log (B40).
                let there = |place: &Address| place.entry.as_deref().is_some_and(|entry| book.entry(entry).is_some());
                all.into_iter().filter(there).map(Row::Place).collect()
            }
            What::Unlocked => {
                let Some(mark) = room.marks.books.get(&book.id) else { return Vec::new() };
                let when = |entry| mark.unlocked.get::<String>(entry).copied();
                let all = book.entries_in_order();
                let mut all: Vec<_> = all.iter().filter_map(|entry| Some((*entry, when(&entry.id)?))).collect();
                all.sort_by_key(|(entry, when)| {
                    Reverse((room.marks.is_unread(&book.id, &entry.category, Some(&entry.id)), *when))
                });
                let place = |entry: &Entry| Address::of(&book.id, Some(&entry.category), Some(&entry.id), -1);
                all.into_iter().map(|(entry, _)| Row::Place(place(entry))).collect()
            }
        }
    }

    /// `createEntryList`.
    fn fill(&mut self, room: &Room<'_>) {
        self.widgets.remove(|widget| matches!(widget.look, Look::EntryRow(_) | Look::CategoryRow(_)));
        self.shown = self.all.clone();
        if let What::Search(field) = &self.what {
            let query = field.value.to_lowercase();
            let say = |text: &Text| say(room.host, text);
            let name = |stack: &mod_api::ItemStack| room.host.hover_name(stack);
            let book = &self.on.book;
            self.shown.retain(|row| match row {
                Row::Entry(id) => book.entry(id).is_some_and(|entry| fits(entry, &query, &say, &name)),
                _ => true,
            });
        }
        self.count = needed(self.shown.len());
        while start(self.open) > self.shown.len() {
            self.open -= 1;
        }
        let right = RIGHT_PAGE - 3;
        let from = start(self.open);
        if self.open > 0 {
            self.lines(LEFT_PAGE, TOP, from, OTHERS);
            self.lines(right, TOP, from + OTHERS, OTHERS);
        } else if self.has_description(room) {
            self.lines(right, TOP + 20, 0, FIRST);
        } else {
            self.lines(LEFT_PAGE, TOP + 20, 0, FIRST);
            self.lines(right, TOP, FIRST, OTHERS);
        }
    }

    fn lines(&mut self, x: i32, y: i32, from: usize, count: usize) {
        for (number, row) in self.shown.iter().skip(from).take(count).enumerate() {
            let rect = [self.at[0] + x, self.at[1] + y + number as i32 * 13, PAGE, 10];
            let book = &self.on.book;
            let entry = |id: &str, place: Option<Address>| {
                let name = book.entry(id).map_or("", |entry| &entry.name);
                Widget::new(Press::Entry(id.to_owned(), place), rect, word(name), Look::EntryRow(id.to_owned()))
            };
            let mut widget = match row {
                Row::Category(id) => {
                    let name = book.category(id).map_or("", |category| &category.name);
                    Widget::new(Press::CategoryRow(id.clone()), rect, word(name), Look::CategoryRow(id.clone()))
                }
                Row::Entry(id) => entry(id, None),
                Row::Place(place) => entry(place.entry.as_deref().unwrap_or_default(), Some(place.clone())),
            };
            if let (What::Category { .. }, Row::Entry(id)) = (&self.what, row) {
                let description = book.entry(id).map_or("", |entry| &entry.description);
                widget = widget.tipped(word(description));
            }
            self.widgets.add(widget);
        }
    }

    // The mouse and the keyboard.

    /// `node` is the book under this one, when it has a frame.
    pub fn click(&mut self, room: &mut Room<'_>, node: Option<&mut Node>, mouse: [f32; 2], button: i32) {
        let more = if matches!(self.what, What::Book) { 20.0 } else { 0.0 };
        let outside = is_outside(self.at, WIDE, more, mouse);
        if outside && matches!(self.what, What::Category { on_node: true, .. }) {
            if let Some(node) = node {
                node.click(room, mouse, button);
            }
            return;
        }
        if button == 0
            && let Some(style) = self.link_at(room, mouse)
            && self.click_link(room, &style)
        {
            return;
        }
        if outside && self.widgets.at(mouse).is_none() {
            return self.close(room);
        }
        if !outside && button == 1 {
            return self.back(room);
        }
        let clicked = self.widgets.click(room, mouse, button);
        if clicked != Clicked::Nothing {
            return self.pressed(room, clicked);
        }
        let at = [mouse[0] - self.at[0] as f32, mouse[1] - self.at[1] as f32];
        if let What::Search(field) = &mut self.what
            && button == 0
            && super::canvas::holds(FIELD, at)
        {
            // Only where the next letter goes: the original doesn't show the cursor.
            field.set_cursor(letters_before(room.host, &field.value, at[0] - FIELD[0] as f32 - 4.0), room.shift());
        }
    }

    fn click_link(&self, room: &mut Room<'_>, style: &TextStyle) -> bool {
        let id = self.on.id().to_owned();
        let (place, leave) = match &self.what {
            What::Book => (Address::of(&id, None, None, 0), Go::LeaveBook),
            What::Category { id: category, .. } => (Address::of(&id, Some(category), None, 0), Go::LeaveCategory),
            // These don't remember where the player was.
            _ => (Address::default(), Go::Pop),
        };
        links::click(room, links::Here { book: &self.on.book, entry: None, place, leave }, style)
    }

    /// `onClose`.
    fn close(&self, room: &mut Room<'_>) {
        match self.what {
            What::Book => room.go(Go::LeaveBook),
            What::Category { on_node: true, .. } => {}
            What::Category { .. } => room.go(Go::CloseCategory),
            _ => room.go(Go::Pop),
        }
    }

    fn back(&self, room: &mut Room<'_>) {
        if (room.history)(self.on.id()) > 0 { room.go(Go::Back) } else { self.close(room) }
    }

    fn pressed(&mut self, room: &mut Room<'_>, clicked: Clicked) {
        let Clicked::Pressed(press) = clicked else { return };
        match press {
            Press::Flip { left } => self.flip(room, left),
            Press::Exit => self.close(room),
            Press::CategoryRow(id) => self.open_row(room, &Row::Category(id), true),
            Press::Entry(id, None) => self.open_row(room, &Row::Entry(id), true),
            Press::Entry(id, Some(place)) => {
                let book = self.on.book.clone();
                if book.entry(&id).is_some_and(|entry| room.eyes(&book).sees_entry(entry)) {
                    self.open_row(room, &Row::Place(place), true);
                }
            }
            Press::Search => room.go(Go::Show(List::Search)),
            Press::Bookmarks => room.go(Go::Show(List::Bookmarks)),
            Press::Unlocked => room.go(Go::Show(List::Unlocked)),
            Press::ReadAll => side::read_all(room, &self.on),
            _ => {}
        }
    }

    /// `handleButtonEntry` and `openOnlyVisibleEntry`.
    fn open_row(&self, room: &mut Room<'_>, row: &Row, by_mouse: bool) {
        let book = &self.on.book;
        match row {
            Row::Category(id) => room.go(Go::Category(id.clone(), Address::of(&book.id, Some(id), None, -1))),
            Row::Entry(id) => {
                if by_mouse && matches!(self.what, What::Search(_)) {
                    room.go(Go::Pop);
                }
                if let Some(entry) = book.entry(id) {
                    room.go(Go::Jump(Address::exactly(&book.id, Some(&entry.category), Some(id), 0)));
                }
            }
            Row::Place(place) => {
                room.go(Go::Pop);
                room.go(Go::Book(place.clone()));
            }
        }
    }

    pub fn can_flip(&self, left: bool) -> bool {
        if left { self.open > 0 } else { self.open + 1 < self.count }
    }

    fn flip(&mut self, room: &mut Room<'_>, left: bool) {
        if self.can_flip(left) {
            self.open += if left { -1 } else { 1 };
            self.fill(room);
            room.turn_page(&self.on.book);
        }
    }

    pub fn wheel(&mut self, room: &mut Room<'_>, node: Option<&mut Node>, mouse: [f32; 2], by: f64) {
        if let (What::Category { on_node: true, .. }, Some(node)) = (&self.what, node)
            && node.wheel_buttons(room, mouse, by)
        {
            return;
        }
        if by != 0.0 {
            self.flip(room, by > 0.0);
        }
    }

    pub fn key(&mut self, room: &mut Room<'_>, key: &str, shift: bool, control: bool) {
        let own = matches!(self.what, What::Book | What::Category { .. });
        if own && key == "key.keyboard.escape" {
            return room.go(if matches!(self.what, What::Book) { Go::LeaveBook } else { Go::LeaveCategory });
        }
        if key == "key.keyboard.enter" && self.shown.len() == 1 {
            return self.open_row(room, &self.shown[0].clone(), false);
        }
        let arrow = Way::of(key).is_some();
        let searches = matches!(self.what, What::Search(_));
        if searches && !arrow && key != "key.keyboard.enter" && self.edit(room, key, shift, control) {
            return;
        }
        match key {
            _ if room.is_debug_key(key) => {}
            "key.keyboard.backspace" => self.back(room),
            "key.keyboard.left" => self.flip(room, true),
            "key.keyboard.right" => self.flip(room, false),
            "key.keyboard.up" | "key.keyboard.down" => {}
            _ if !searches && room.is_inventory_key(key) => room.go(Go::CloseAll),
            "key.keyboard.escape" => self.close(room),
            "key.keyboard.tab" => self.widgets.tab(shift),
            "key.keyboard.enter" | "key.keyboard.keypad.enter" | "key.keyboard.space" => {
                let clicked = self.widgets.enter(room);
                self.pressed(room, clicked);
            }
            _ => {}
        }
    }

    /// `EditBox.keyPressed`: whether the key was for the field.
    fn edit(&mut self, room: &Room<'_>, key: &str, shift: bool, control: bool) -> bool {
        let What::Search(field) = &mut self.what else { return false };
        let before = field.value.clone();
        let only_control = control && !shift && room.host.modifiers().bits & 4 == 0;
        let edit = match key.trim_start_matches("key.keyboard.") {
            "backspace" => Some(EditKey::Backspace),
            "delete" => Some(EditKey::Delete),
            "home" => Some(EditKey::Home),
            "end" => Some(EditKey::End),
            "a" if only_control => Some(EditKey::SelectAll),
            letter @ ("c" | "x" | "v") if only_control => {
                if letter == "v" {
                    field.insert_text(&clipboard::paste(room.host));
                } else {
                    clipboard::copy(room.host, &field.selected_text());
                }
                if letter == "x" {
                    field.insert_text("");
                }
                None
            }
            _ => return false,
        };
        if let Some(edit) = edit {
            field.key(edit, control, shift);
        }
        if field.value != before {
            self.fill(room);
        }
        true
    }

    /// `charTyped`.
    pub fn typed(&mut self, room: &Room<'_>, letter: char) {
        let What::Search(field) = &mut self.what else { return };
        let before = field.value.clone();
        field.insert_text(letter.encode_utf8(&mut [0; 4]));
        if field.value != before {
            self.fill(room);
        }
    }

    // Drawing.

    fn text(&self, room: &Room<'_>) -> Option<Block> {
        if self.open != 0 || !self.has_description(room) {
            return None;
        }
        let (words, moved) = self.left();
        let rect = if moved { in_index(&self.on.book.theme, INFO) } else { INFO };
        Some(Block::fitting(room.host, words, rect))
    }

    fn link_at(&self, room: &Room<'_>, mouse: [f32; 2]) -> Option<TextStyle> {
        self.text(room)?.hit(room.host, [mouse[0] - self.at[0] as f32, mouse[1] - self.at[1] as f32])
    }

    pub fn draw(&mut self, canvas: &mut Canvas<'_>, room: &Room<'_>, mouse: [i32; 2], keyboard: bool) {
        let on = self.on.clone();
        let [left, top] = self.at;
        canvas.no_hint();
        canvas.push();
        canvas.shift(left as f32, top as f32);
        canvas.sprite(&on.looks.get(looks::DOUBLE_PAGE), 0, 0);
        let text = self.text(room);
        if self.open == 0 {
            self.first(canvas, text.as_ref());
        }
        if let What::Search(field) = &self.what {
            if !field.value.is_empty() {
                canvas.sprite(&on.looks.get(looks::SEARCH_FIELD), FIELD[0] - 8, FIELD[1]);
                canvas.text(&Text::literal(field.value.clone()), FIELD[0] + 7, FIELD[1] + 1, 0xFF00_0000, false);
            }
            // The other lists have such a text too, in a color that can't be seen.
            if self.shown.is_empty() {
                canvas.centered(&word(i18n::SEARCH_NO_RESULTS), RIGHT_PAGE + PAGE / 2, 80, 0xFF33_3333);
                if !field.value.is_empty() {
                    canvas.push();
                    canvas.scale(2.0);
                    canvas.centered(&word(i18n::SEARCH_NO_RESULTS_SAD), RIGHT_PAGE / 2 + PAGE / 4, 47, 0xFF99_9999);
                    canvas.pop();
                }
            }
        }
        canvas.pop();
        let eyes = room.eyes(&on.book);
        let read_tip = side::update(room, &on, &eyes, &mut self.widgets, mouse);
        let flips = [self.can_flip(true), self.can_flip(false)];
        for widget in &mut self.widgets.all {
            if let Press::Flip { left } = widget.press {
                widget.active = flips[usize::from(!left)];
            }
        }
        let marks = &*room.marks;
        let unread = |entry: Option<&str>, category: &str| marks.is_unread(on.id(), category, entry);
        let font = room.font(&on.book.font);
        let paint = Paint {
            on: &on,
            eyes: &eyes,
            unread: &unread,
            clock: room.clock,
            elapsed: canvas.draw.game_time_delta_ticks(),
            font: &font,
            selected: None,
            open_tab: None,
            keyboard,
        };
        self.widgets.draw(canvas, mouse, &paint, |_| true);
        if let Some(lines) = read_tip {
            let tip = tip::gathered(canvas, lines, mouse);
            canvas.tooltip(tip);
        }
        let at = [mouse[0] - left, mouse[1] - top].map(|side| side as f32);
        if let Some(style) = text.and_then(|text| text.hit(room.host, at)) {
            links::hover(canvas, room, &on.book, None, &style, mouse);
        }
    }

    /// The titles and the text of the first two pages.
    fn first(&self, canvas: &mut Canvas<'_>, text: Option<&Block>) {
        let theme = &self.on.book.theme;
        let left = LEFT_PAGE + PAGE / 2;
        let right = RIGHT_PAGE + PAGE / 2;
        let title = self.title();
        canvas.push();
        if matches!(self.what, What::Book | What::Category { .. }) {
            let scale = ((PAGE - 4) as f32 / canvas.width(&title) as f32).min(1.0);
            if scale < 1.0 {
                canvas.shift(left as f32 * (1.0 - scale), TOP as f32 * (1.0 - scale));
                canvas.scale(scale);
            }
        }
        canvas.centered(&title, left, TOP, theme.title_color);
        canvas.pop();
        self.on.separator(canvas, left, TOP + 12);
        let Some(text) = text else { return };
        let list = match self.what {
            What::Book | What::Category { .. } => i18n::CATEGORY_INDEX_LIST_TITLE,
            What::Search(_) => i18n::SEARCH_ENTRY_LIST_TITLE,
            What::Bookmarks => i18n::BOOKMARKS_ENTRY_LIST_TITLE,
            What::Unlocked => i18n::RECENTLY_UNLOCKED_ENTRY_LIST_TITLE,
        };
        canvas.centered(&word(list), right, TOP, theme.title_color);
        self.on.separator(canvas, right, TOP + 12);
        text.draw(canvas, theme.text_color);
    }
}

/// A text as the player reads it.
pub fn say(host: &dyn ClientHost, text: &Text) -> String {
    host.text_string(text).unwrap_or_default()
}

/// How many letters stand left of a place.
fn letters_before(host: &dyn ClientHost, text: &str, wide: f32) -> usize {
    let fits = |count: &usize| {
        let part: String = text.chars().take(*count).collect();
        host.text_width(&Text::literal(part)).unwrap_or_default() as f32 <= wide
    };
    (1..=text.chars().count()).take_while(fits).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_goes_on_the_next_pages() {
        assert_eq!([0, 1, 2].map(start), [0, 9, 31]);
        assert_eq!([0, 9, 10, 31, 32].map(needed), [1, 1, 2, 2, 3]);
    }

    #[test]
    fn a_click_beside_the_book_is_outside() {
        let at = [100, 50];
        assert!(!is_outside(at, WIDE, 0.0, [81.0, 31.0]) && is_outside(at, WIDE, 0.0, [79.0, 60.0]));
        assert!(is_outside(at, WIDE, 0.0, [393.0, 60.0]) && !is_outside(at, WIDE, 20.0, [393.0, 60.0]));
    }
}
