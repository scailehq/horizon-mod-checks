//! An open entry: `BookEntryScreen`, the one with two pages and the one with a single page, and its side tabs.
use super::canvas::{Canvas, holds};
use super::index::{self, HIGH};
use super::links::{self, Here};
use super::pages::{self, Scene, Sheet};
use super::room::{Dressed, Go, Room};
use super::scholar::{self, Scholar, Spot};
use super::side;
use super::widget::{Clicked, Look, Paint, Press, Way, Widget, Widgets};
use crate::i18n;
use crate::looks;
use crate::marks::Address;
use crate::model::page::{Page, PageKind, Side, Tab};
use crate::model::{Entry, Pages, Scholarship, Words};
use crate::network::Act;
use crate::viewer;
use mod_api::{ClientHost, ItemStack, Text};
use std::sync::Arc;

/// Where pages begin.
const TOP: i32 = 15;
const LEFT: i32 = 12;
const RIGHT: i32 = 141;
/// How wide a book with a single page is, and the page of a tab.
const SINGLE: i32 = 145;
const PICTURE: i32 = 178;
/// `getOverlayLeft`.
const TAB_LEFT: i32 = (index::WIDE - SINGLE) / 2;
/// `MOUSE_OUT_OF_BOOK`.
const NOWHERE: [i32; 2] = [-10_000; 2];
/// Where the page of a tab is among the pages on the screen.
const TAB: usize = 2;

/// `DisplayPage`.
struct Leaf {
    page: Arc<Page>,
    /// Its number in the book's file.
    number: i32,
    /// The research at the end that isn't in the file.
    trailing: bool,
    /// The lines of a text that goes on from the page before.
    more: Option<Vec<Text>>,
}

pub struct Open {
    pub on: Dressed,
    pub entry: Arc<Entry>,
    pub widgets: Widgets,
    scholar: Scholar,
    leaves: Vec<Leaf>,
    /// `openPagesIndex`.
    open: i32,
    /// The left page, the right page and the one of an open tab.
    sheets: [Option<Sheet>; 3],
    tab: Option<usize>,
    ticks: i32,
    at: [i32; 2],
    /// The item under the mouse: `tooltipStack`.
    under: Option<ItemStack>,
    /// What the texts were laid out for.
    language: Option<String>,
}

/// `getOpenPagesIndexForPage`: where a page of the file is now.
fn find(leaves: &[(i32, bool)], double: bool, wanted: i32) -> i32 {
    for (at, (number, goes_on)) in leaves.iter().enumerate() {
        if !goes_on && *number == wanted {
            return if double { at as i32 & -2 } else { at as i32 };
        }
        if double && *number > wanted {
            break;
        }
    }
    if double { 0 } else { wanted }
}

impl Open {
    pub fn new(on: Dressed, entry: Arc<Entry>) -> Open {
        Open {
            on,
            entry,
            widgets: Widgets::default(),
            scholar: Scholar::default(),
            leaves: Vec::new(),
            open: 0,
            sheets: [None, None, None],
            tab: None,
            ticks: 0,
            at: [0; 2],
            under: None,
            language: None,
        }
    }

    fn is_double(&self) -> bool {
        self.on.book.pages == Pages::Double
    }

    fn step(&self) -> i32 {
        if self.is_double() { 2 } else { 1 }
    }

    fn wide(&self) -> i32 {
        if self.is_double() { index::WIDE } else { SINGLE }
    }

    /// Whether the entry shows its research in this way.
    fn shows_research(&self, how: Scholarship) -> bool {
        self.entry.research().is_some() && self.on.book.scholarship_of(&self.entry) == how
    }

    /// `getReservedFirstPageHeight`.
    fn reserved(&self, room: &Room<'_>) -> i32 {
        if self.shows_research(Scholarship::FirstPage) { self.scholar.most(room, &self.entry, None) } else { 0 }
    }

    // Which pages there are.

    fn position(&self, wanted: i32) -> i32 {
        let leaves: Vec<_> = self.leaves.iter().map(|leaf| (leaf.number, leaf.more.is_some())).collect();
        find(&leaves, self.is_double(), wanted)
    }

    fn leaf(&self) -> Option<&Leaf> {
        self.leaves.get(usize::try_from(self.open).ok()?)
    }

    fn clamp(&mut self) {
        self.open = self.open.clamp(0, (self.leaves.len() as i32 - 1).max(0));
    }

    /// `rebuildDisplayPages`.
    fn lay_out(&mut self, room: &Room<'_>) {
        let before = self.leaf().map(|leaf| (self.open, leaf.number));
        let book = self.on.book.clone();
        let reserved = self.reserved(room);
        let mut leaves = Vec::new();
        {
            let eyes = room.eyes(&book);
            for (number, page) in self.entry.pages().iter().enumerate() {
                if !eyes.sees(&page.condition) {
                    continue;
                }
                let reserved = if leaves.is_empty() { reserved } else { 0 };
                let leaf = |more| Leaf { page: page.clone(), number: number as i32, trailing: false, more };
                let others = pages::others(room.host, &book, page, reserved);
                leaves.push(leaf(None));
                leaves.extend(others.into_iter().map(|lines| leaf(Some(lines))));
            }
        }
        if self.shows_research(Scholarship::TrailingPage) {
            let page = Page {
                id: "__scholarship".to_owned(),
                title: Words::default(),
                text: Words::default(),
                condition: crate::model::condition::Condition::default(),
                associated: Vec::new(),
                auto_scale: None,
                page_split: None,
                kind: PageKind::Scholarship { stage: None },
            };
            let number = (self.entry.pages().len() + self.entry.tabs().len()) as i32;
            leaves.push(Leaf { page: Arc::new(page), number, trailing: true, more: None });
        }
        self.leaves = leaves;
        self.language = room.host.client_session().client_language();
        if let Some((open, number)) = before {
            let same = self.leaves.get(open as usize).is_some_and(|leaf| leaf.number == number);
            self.open = if same { open } else { self.position(number) };
        }
        self.clamp();
    }

    /// `getAuthoredPageNumber`: the page of the file for the bookmark.
    fn marked_page(&self) -> i32 {
        match self.leaf() {
            Some(leaf) if leaf.trailing => {
                self.leaves.iter().rev().find(|leaf| !leaf.trailing).map_or(0, |leaf| leaf.number)
            }
            Some(leaf) => leaf.number,
            None => self.open / self.step(),
        }
    }

    /// `getPersistableOpenPagesIndex`.
    pub fn kept_page(&self) -> i32 {
        if self.leaf().is_some_and(|leaf| leaf.trailing) { (self.open - 1).max(0) } else { self.open }
    }

    /// `pushCurrentToHistory`.
    fn place(&self) -> Address {
        let number = self.leaf().map_or(0, |leaf| leaf.number);
        let shown = self.open.clamp(0, (self.leaves.len() as i32 - 1).max(0));
        Address {
            display_page: shown,
            ..Address::of(self.on.id(), Some(&self.entry.category), Some(&self.entry.id), number)
        }
    }

    /// `loadState`, before it is shown.
    pub fn start(&mut self, room: &Room<'_>, address: &Address, saved: i32) {
        self.lay_out(room);
        if address.page == -1 {
            self.open = if address.ignore_saved_page { 0 } else { saved };
            return self.clamp();
        }
        let shown = usize::try_from(address.display_page).ok().and_then(|at| self.leaves.get(at));
        self.open = match shown {
            Some(leaf) if leaf.number == address.page => address.display_page,
            _ => {
                let wanted = self.position(address.page);
                if !(0..self.leaves.len() as i32).contains(&wanted) {
                    crate::log::warn(&format!(
                        "Tried to change to page index {} corresponding with openPagesIndex {wanted} but max open pages \
                         index is {}.",
                        address.page,
                        self.leaves.len()
                    ));
                    return;
                }
                wanted
            }
        };
    }

    /// `init`, also when the window has another size.
    pub fn build(&mut self, room: &Room<'_>) {
        self.at = [(room.size[0] - self.wide()) / 2, (room.size[1] - PICTURE) / 2];
        let [left, top] = self.at;
        self.widgets.clear();
        let wide = self.wide();
        index::navigation(&mut self.widgets, self.at, wide, true);
        let bottom = if self.is_double() { HIGH } else { PICTURE };
        for widget in &mut self.widgets.all {
            if let Press::Flip { .. } = widget.press {
                widget.rect[1] = top + bottom - 6;
            }
        }
        let rect = [room.size[0] / 2 - 9, top + bottom - 4, 18, 9];
        self.widgets.add(Widget::simple(Press::Back, rect, looks::BACK, i18n::BUTTON_BACK, i18n::BUTTON_BACK_TOOLTIP));
        if self.is_double() {
            self.bookmark(room);
            let rect = [left + TAB_LEFT + SINGLE - 12 + 2, top - 2, 12, 12];
            let name = i18n::BUTTON_CLOSE_TAB;
            self.widgets.add(Widget::simple(Press::CloseTab, rect, looks::TAB_CLOSE, name, name));
        }
        self.lay_out(room);
        if self.tab.is_some_and(|tab| !self.shows_tab(room, tab)) {
            self.tab = None;
        }
        self.show(room);
        self.tabs(room);
    }

    /// `beginDisplayPages`, with the page of an open tab.
    fn show(&mut self, room: &Room<'_>) {
        let reserved = if self.open == 0 { self.reserved(room) } else { 0 };
        let double = self.is_double();
        let mut sheets = [None, None, None];
        {
            let scene = self.scene();
            let one = |at: i32, x: i32, reserved: i32| {
                let leaf = self.leaves.get(usize::try_from(at).ok()?)?;
                Some(match &leaf.more {
                    Some(lines) => Sheet::more(&self.on, leaf.page.clone(), [x, TOP], lines.clone()),
                    None => Sheet::new(room, &scene, leaf.page.clone(), [x, TOP], reserved, true),
                })
            };
            sheets[0] = one(self.open, LEFT, reserved);
            if double {
                sheets[1] = one(self.open + 1, RIGHT, 0);
            }
            if let Some(tab) = self.tab.and_then(|tab| self.entry.tabs().get(tab)) {
                sheets[TAB] = Some(Sheet::new(room, &scene, tab.page.clone(), [TAB_LEFT + LEFT, TOP], 0, false));
            }
        }
        self.sheets = sheets;
        self.widgets.remove(|widget| matches!(widget.press, Press::Picture { .. } | Press::Preview { .. }));
        for (number, sheet) in self.sheets.iter().enumerate() {
            // The pages under a tab have no buttons.
            if let Some(sheet) = sheet
                && self.tab.is_some() == (number == TAB)
            {
                sheet.widgets(self.at, number).into_iter().for_each(|widget| self.widgets.add(widget));
            }
        }
    }

    fn scene(&self) -> Scene<'_> {
        Scene { on: &self.on, entry: &self.entry, scholar: &self.scholar, book: self.at, ticks: self.ticks }
    }

    /// `onPageChanged`.
    fn changed(&mut self, room: &Room<'_>) {
        self.show(room);
        self.refresh_tabs(room);
    }

    /// `rebuildDisplayPages` and `onPageChanged`: something is different in the books or on this computer.
    pub fn again(&mut self, room: &Room<'_>) {
        self.lay_out(room);
        self.changed(room);
    }

    /// `onSyncResearchStateMessage`.
    pub fn researched(&mut self, room: &Room<'_>) {
        self.scholar.forget();
        self.again(room);
    }

    /// `onSyncBookVisualStatesMessage`.
    pub fn marked(&mut self, room: &Room<'_>) {
        self.bookmark(room);
        self.refresh_tabs(room);
    }

    /// `tick`.
    pub fn tick(&mut self, room: &Room<'_>) {
        if !room.shift() {
            self.ticks = self.ticks.wrapping_add(1) & i32::MAX;
        }
        if self.language != room.host.client_session().client_language() {
            self.again(room);
        }
    }

    // The bookmark.

    fn mark(&self, room: &Room<'_>) -> Option<Address> {
        let marks = &room.marks.books.get(self.on.id())?.bookmarks;
        marks.iter().find(|place| place.entry.as_deref() == Some(&*self.entry.id)).cloned()
    }

    /// `updateBookmarksButton`. A book with single pages has none at first, but the original also makes it when the
    /// server tells what the player read, so there it only comes the first time that an entry opens.
    fn bookmark(&mut self, room: &Room<'_>) {
        self.widgets.remove(|widget| matches!(widget.press, Press::AddBookmark | Press::RemoveBookmark));
        let at = [self.at[0] + index::WIDE, self.at[1] + HIGH - 30];
        let mut button = match self.mark(room) {
            Some(_) => {
                side::button(&self.on, Press::RemoveBookmark, looks::REMOVE_BOOKMARK_ICON, at, i18n::REMOVE_BOOKMARK)
            }
            None => side::button(&self.on, Press::AddBookmark, looks::ADD_BOOKMARK_ICON, at, i18n::ADD_BOOKMARK),
        };
        button.rect[2] -= super::widget::SLIDE;
        self.widgets.add(button);
    }

    fn set_bookmark(&mut self, room: &mut Room<'_>, wanted: bool) {
        let there = self.mark(room);
        let all = &mut room.marks.book(self.on.id()).bookmarks;
        match there {
            None if wanted => {
                let (category, entry) = (&*self.entry.category, &*self.entry.id);
                let place = Address::exactly(self.on.id(), Some(category), Some(entry), self.marked_page());
                all.push(place.clone());
                room.go(Go::Tell(Act::AddBookmark { address: place.to_json().to_string() }));
            }
            Some(place) if !wanted => {
                all.retain(|other| *other != place);
                // The original has this message but never sends it, so on a server the bookmark comes back (B36).
                room.go(Go::Tell(Act::RemoveBookmark { address: place.to_json().to_string() }));
            }
            _ => return,
        }
        self.bookmark(room);
    }

    // The tabs at the sides, `EntryTabController`.

    fn tab(&self, tab: usize) -> Option<&Tab> {
        self.entry.tabs().get(tab).map(|tab| &**tab)
    }

    /// `isVisible`.
    fn shows_tab(&self, room: &Room<'_>, tab: usize) -> bool {
        let Some(tab) = self.tab(tab) else { return false };
        let eyes = room.eyes(&self.on.book);
        let open = usize::try_from(self.open).unwrap_or_default();
        let is_open = |anchor: &String| self.leaves.iter().skip(open).take(2).any(|leaf| leaf.page.id == *anchor);
        eyes.sees(&tab.page.condition) && eyes.sees(&tab.condition) && tab.anchor.as_ref().is_none_or(is_open)
    }

    /// `updateButtons`.
    fn tabs(&mut self, room: &Room<'_>) {
        self.widgets.remove(|widget| matches!(widget.press, Press::Tab(_)));
        if !self.is_double() {
            return;
        }
        let [left, top] = self.at;
        for (side, x, bottom) in [(Side::Right, left + index::WIDE, HIGH - 30), (Side::Left, left - 28, HIGH - 10)] {
            let is_there = |at: &usize| self.entry.tabs()[*at].side == side && self.shows_tab(room, *at);
            let all: Vec<usize> = (0..self.entry.tabs().len()).filter(is_there).collect();
            let step = ((bottom - 8) / all.len().max(1) as i32).min(22);
            for (number, at) in all.into_iter().enumerate() {
                let tab = &self.entry.tabs()[at];
                let stack = tab.page.icon();
                let look = Look::Tab { left: side == Side::Left, icon: tab.icon.clone(), stack: stack.cloned() };
                let rect = [x, top + 8 + number as i32 * step, 28, 20];
                let mut widget = Widget::new(Press::Tab(at), rect, Text::literal(""), look);
                widget.tip = tab.title.clone().or_else(|| name_of(room.host, stack?));
                self.widgets.add(widget);
            }
        }
    }

    /// `refresh`.
    fn refresh_tabs(&mut self, room: &Room<'_>) {
        if self.tab.is_some_and(|tab| !self.shows_tab(room, tab)) {
            self.close_tab(room);
        }
        self.tabs(room);
    }

    fn close_tab(&mut self, room: &Room<'_>) {
        if self.tab.take().is_some() {
            self.show(room);
        }
    }

    /// `EntryTabController.open`: a second time closes it.
    fn open_tab(&mut self, room: &Room<'_>, tab: usize) {
        if self.tab == Some(tab) {
            return self.close_tab(room);
        }
        if self.shows_tab(room, tab) {
            self.tab = Some(tab);
            self.show(room);
        }
    }

    /// `openTab`, for whoever opens the entry at one of its tabs.
    pub fn show_tab(&mut self, room: &Room<'_>, tab: usize) {
        if self.is_double() && self.tab != Some(tab) {
            self.open_tab(room, tab);
        }
    }

    // The mouse and the keyboard.

    fn can_flip(&self, left: bool) -> bool {
        self.tab.is_none() && if left { self.open > 0 } else { self.open + self.step() < self.leaves.len() as i32 }
    }

    fn flip(&mut self, room: &mut Room<'_>, left: bool) {
        if self.can_flip(left) {
            self.open += if left { -self.step() } else { self.step() };
            self.changed(room);
            room.turn_page(&self.on.book);
        }
    }

    fn back(&self, room: &mut Room<'_>) {
        room.go(if (room.history)(self.on.id()) > 0 { Go::Back } else { Go::CloseEntry });
    }

    /// The pages that the mouse can reach.
    fn reachable(&self) -> &[Option<Sheet>] {
        if self.tab.is_some() { &self.sheets[TAB..] } else { &self.sheets[..TAB] }
    }

    /// `renderFirstPage`: the research at the bottom of the first page.
    fn first_page(&self, room: &Room<'_>) -> Option<(Arc<super::rows::Block>, Spot)> {
        if self.open != 0 || !self.shows_research(Scholarship::FirstPage) {
            return None;
        }
        let block = self.scholar.block(room, &self.entry, None);
        let top = scholar::top(&block, TOP);
        (!block.is_empty()).then_some((block, Spot { x: LEFT, top }))
    }

    /// `isInOverlayPage`.
    fn is_on_tab(&self, mouse: [f32; 2]) -> bool {
        holds([self.at[0] + TAB_LEFT, self.at[1], SINGLE, PICTURE], mouse)
    }

    pub fn click(&mut self, room: &mut Room<'_>, mouse: [f32; 2], button: i32) {
        if self.tab.is_some() {
            if button == 1 && !(viewer::is_there() && self.under.is_some()) {
                let hit = |sheet: &Sheet| sheet.click_recipe(room.host, sheet.local(self.at, mouse), true);
                if viewer::is_there() && self.is_on_tab(mouse) && self.reachable().iter().flatten().any(hit) {
                    return;
                }
                return self.close_tab(room);
            }
            if button == 0 && !self.is_on_tab(mouse) {
                let clicked = self.widgets.click(room, mouse, button);
                return match clicked {
                    Clicked::Pressed(press) => self.pressed(room, press),
                    _ => self.close_tab(room),
                };
            }
        }
        let entry = self.entry.clone();
        let place = self.place();
        let [left, top] = self.at.map(|side| side as f32);
        if self.tab.is_none()
            && let Some((block, spot)) = self.first_page(room)
            && self.scholar.click(room, &entry, &block, spot, [mouse[0] - left, mouse[1] - top], place.clone())
        {
            return;
        }
        if button == 0 {
            let hit = |sheet: &Sheet| sheet.hit(room.host, sheet.local(self.at, mouse));
            if let Some(style) = self.reachable().iter().flatten().find_map(hit) {
                let here = Here { book: &self.on.book, entry: Some(&entry.id), place: place.clone(), leave: Go::LeaveEntry };
                if links::click(room, here, &style) {
                    return;
                }
            }
        }
        if viewer::is_there() && matches!(button, 0 | 1) {
            let uses = button == 1 || room.shift();
            if let Some(stack) = self.under.clone() {
                return room.go(Go::Lookup { stack, uses });
            }
            let hit = |sheet: &Sheet| sheet.click_recipe(room.host, sheet.local(self.at, mouse), uses);
            if self.reachable().iter().flatten().any(hit) {
                return;
            }
        }
        // Also for a book with a single page, as wide as the original thinks that it is.
        let outside = index::is_outside(self.at, index::WIDE, 0.0, mouse);
        if outside && self.widgets.at(mouse).is_none() {
            return room.go(Go::CloseEntry);
        }
        if !outside && button == 1 {
            return self.back(room);
        }
        match self.widgets.click(room, mouse, button) {
            Clicked::Pressed(press) => return self.pressed(room, press),
            Clicked::Swallowed => return,
            Clicked::Nothing => {}
        }
        if outside {
            return;
        }
        let research = |sheet: &Sheet| {
            let (block, spot) = sheet.research(room, &entry, &self.scholar)?;
            Some((block, spot, sheet.local(self.at, mouse)))
        };
        let found: Vec<_> = self.reachable().iter().flatten().filter_map(research).collect();
        for (block, spot, mouse) in found {
            if self.scholar.click(room, &entry, &block, spot, mouse, place.clone()) {
                return;
            }
        }
    }

    fn pressed(&mut self, room: &mut Room<'_>, press: Press) {
        match press {
            Press::Flip { left } => self.flip(room, left),
            Press::Exit => room.go(Go::CloseEntry),
            Press::Back => self.back(room),
            Press::AddBookmark => self.set_bookmark(room, true),
            Press::RemoveBookmark => self.set_bookmark(room, false),
            Press::Tab(tab) => self.open_tab(room, tab),
            Press::CloseTab => self.close_tab(room),
            Press::Picture { sheet, forward } => {
                if let Some(sheet) = &mut self.sheets[sheet] {
                    sheet.turn(forward);
                }
            }
            Press::Preview { sheet, layers } => {
                let page = self.sheets[sheet].as_ref().map(|sheet| &sheet.page);
                if let Some(page) = page
                    && let PageKind::Multiblock { multiblock, .. } = &page.kind
                {
                    let name = match &page.title {
                        Words::Ready(name) => name.clone(),
                        Words::Key(key) | Words::Rendered { key, .. } => super::room::word(key),
                    };
                    room.go(Go::Preview { multiblock: multiblock.clone(), name, layers });
                    room.go(Go::LeaveEntry);
                }
            }
            _ => {}
        }
    }

    pub fn wheel(&mut self, room: &mut Room<'_>, by: f64) {
        if by != 0.0 {
            self.flip(room, by > 0.0);
        }
    }

    pub fn key(&mut self, room: &mut Room<'_>, key: &str, shift: bool) {
        if self.tab.is_some() && matches!(key, "key.keyboard.escape" | "key.keyboard.backspace") {
            return self.close_tab(room);
        }
        match key {
            "key.keyboard.escape" => room.go(Go::LeaveEntry),
            _ if room.is_debug_key(key) => {}
            "key.keyboard.backspace" => self.back(room),
            _ if Way::of(key).is_some() => match Way::of(key) {
                Some(Way::Left) => self.flip(room, true),
                Some(Way::Right) => self.flip(room, false),
                _ => {}
            },
            _ if room.is_inventory_key(key) => room.go(Go::CloseAll),
            "key.keyboard.tab" => self.widgets.tab(shift),
            "key.keyboard.enter" | "key.keyboard.keypad.enter" | "key.keyboard.space" => {
                if let Clicked::Pressed(press) = self.widgets.enter(room) {
                    self.pressed(room, press);
                }
            }
            _ => {}
        }
    }

    // Drawing.

    pub fn draw(&mut self, canvas: &mut Canvas<'_>, room: &Room<'_>, mouse: [i32; 2], keyboard: bool) {
        let on = self.on.clone();
        let [left, top] = self.at;
        let below = if self.tab.is_some() { NOWHERE } else { mouse };
        canvas.no_hint();
        canvas.push();
        canvas.shift(left as f32, top as f32);
        let background = if self.is_double() { looks::DOUBLE_PAGE } else { looks::SINGLE_PAGE };
        canvas.sprite(&on.looks.get(background), 0, 0);
        let mut sheets = std::mem::take(&mut self.sheets);
        for sheet in sheets[..TAB].iter_mut().flatten() {
            sheet.draw(canvas, room, &self.scene(), below);
        }
        if let Some((block, spot)) = self.first_page(room) {
            let on_book = [below[0] - left, below[1] - top];
            self.scholar.draw(canvas, room, &on, &block, spot, on_book, below, self.tab.is_none());
        }
        if let Some(sheet) = &mut sheets[TAB] {
            let dim = on.book.theme.tab_dim_color;
            if dim >> 24 != 0 {
                canvas.fill(0, 0, index::WIDE, PICTURE, dim);
            }
            canvas.sprite_in(&on.looks.get(looks::TAB_PAGE), [TAB_LEFT, 0, SINGLE, PICTURE]);
            sheet.draw(canvas, room, &self.scene(), mouse);
        }
        self.sheets = sheets;
        self.under = canvas.told_item().cloned();
        canvas.pop();
        let flips = [self.can_flip(true), self.can_flip(false)];
        let can_go_back = (room.history)(on.id()) > 0;
        for widget in &mut self.widgets.all {
            widget.active = match widget.press {
                Press::Flip { left } => flips[usize::from(!left)],
                Press::Back => can_go_back,
                Press::CloseTab => self.tab.is_some(),
                Press::Picture { sheet, forward } => {
                    self.sheets[sheet].as_ref().is_some_and(|sheet| sheet.can_turn(forward))
                }
                _ => true,
            };
        }
        let eyes = room.eyes(&on.book);
        let font = room.font(&on.book.font);
        let paint = Paint {
            on: &on,
            eyes: &eyes,
            unread: &|_, _| false,
            clock: room.clock,
            elapsed: canvas.draw.game_time_delta_ticks(),
            font: &font,
            selected: None,
            open_tab: self.tab,
            keyboard,
        };
        self.widgets.draw(canvas, mouse, &paint, |_| true);
    }
}

fn name_of(host: &dyn ClientHost, stack: &ItemStack) -> Option<Text> {
    host.hover_name_text(stack).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_found_where_it_begins() {
        // The second page of the file goes on, and the third can't be seen.
        let leaves = [(0, false), (1, false), (1, true), (3, false)];
        assert_eq!([0, 1, 2, 3, 9].map(|page| find(&leaves, true, page)), [0, 0, 0, 2, 0]);
        assert_eq!([0, 1, 2, 3, 9].map(|page| find(&leaves, false, page)), [0, 1, 2, 3, 9]);
    }
}
