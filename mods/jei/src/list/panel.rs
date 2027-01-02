//! One list on the screen, with its pages or its scroll bar: `IngredientGrid`,
//! `IngredientGridWithNavigation` and its controller, `IngredientGridPageState`,
//! `IngredientGridScrollState`, `IngredientGridKeyboardNavigation` and `IngredientGridResizer`.
use super::element::Element;
use super::layout::{self, Layout, SLOT, Settings};
use crate::api::Scalable;
use crate::api::{Context, HorizontalAlignment, Picture, Rect, RenderContext, Sprite, VerticalAlignment};
use crate::config::BackgroundStyle;
use crate::gui::clipped;
use crate::gui::colors::{self, GuiColor};
use crate::gui::icon_button::{IconButton, draw_pages};
use crate::gui::scroll::{self, Amount, Scrollbar};
use crate::input::Input;
use mod_api::{CursorShape, DrawContext};
use std::sync::Arc;

/// One place.
#[derive(Clone)]
pub struct Slot {
    /// Where, 18 by 18.
    pub area: Rect,
    /// Whether something is in its way.
    pub blocked: bool,
    /// What is on it.
    pub element: Option<Element>,
}

/// Something of a list that can be held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// The edge, for another size.
    Edge,
    /// The scroll bar.
    Bar,
    /// To the next page.
    Next,
    /// To the page before.
    Back,
}

/// `ResizeHandle`: the edges that move together.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Edges {
    left: bool,
    right: bool,
    top: bool,
    bottom: bool,
}

impl Edges {
    const SIZE: i32 = 5;
    /// The edges at a place.
    pub fn at(area: Rect, [x, y]: [f64; 2]) -> Self {
        if !area.contains(x, y) {
            return Self::default();
        }
        Self { left: x < f64::from(area.x + Self::SIZE), right: x >= f64::from(area.right() - Self::SIZE), top: y < f64::from(area.y + Self::SIZE), bottom: y >= f64::from(area.bottom() - Self::SIZE) }
    }
    /// Left or right.
    pub fn horizontal(self) -> bool {
        self.left || self.right
    }
    /// Top or bottom.
    pub fn vertical(self) -> bool {
        self.top || self.bottom
    }
    /// Any.
    pub fn any(self) -> bool {
        self.horizontal() || self.vertical()
    }
    /// The mouse's shape over them.
    pub fn cursor(self, draw: &mut dyn DrawContext) {
        match (self.horizontal(), self.vertical()) {
            (true, true) => draw.request_cursor(CursorShape::ResizeAll),
            (true, false) => draw.request_cursor(CursorShape::ResizeEw),
            (false, true) => draw.request_cursor(CursorShape::ResizeNs),
            (false, false) => {}
        }
    }
    /// Only those where the list isn't held against something.
    pub fn without(self, horizontal: HorizontalAlignment, vertical: VerticalAlignment) -> Self {
        Self {
            left: self.left && horizontal != HorizontalAlignment::Left,
            right: self.right && horizontal != HorizontalAlignment::Right,
            top: self.top && vertical != VerticalAlignment::Top,
            bottom: self.bottom && vertical != VerticalAlignment::Bottom,
        }
    }
}

/// `ResizeDrag`.
#[derive(Clone, Copy, Debug)]
pub struct Resizing {
    /// Which edges are held.
    pub edges: Edges,
    /// Where they were taken.
    pub start: [f64; 2],
    /// How big it was then.
    pub size: [i32; 2],
}

impl Resizing {
    /// How big it is with the mouse at `mouse`.
    pub fn size_at(&self, mouse: [f64; 2], centered: [bool; 2], least: [i32; 2], most: [i32; 2]) -> [i32; 2] {
        let side = |i: usize, held: bool, reversed: bool| {
            if !held {
                return self.size[i];
            }
            let moved = (mouse[i] - self.start[i]) * if reversed { -1.0 } else { 1.0 } * if centered[i] { 2.0 } else { 1.0 };
            ((f64::from(self.size[i]) + moved + 0.5).floor() as i32).clamp(least[i].min(most[i]), most[i])
        };
        [side(0, self.edges.horizontal(), self.edges.left), side(1, self.edges.vertical(), self.edges.top)]
    }
}

struct Resize {
    drag: Resizing,
    most: [i32; 2],
    columns: i32,
    rows: i32,
}

/// A list with its places.
pub struct Panel {
    /// Its settings.
    pub settings: Settings,
    elements: Arc<[Element]>,
    room: Option<Rect>,
    blocked: Vec<Rect>,
    mouse: Option<[i32; 2]>,
    layout: Layout,
    active: bool,
    slots: Vec<Slot>,
    row_offset: i32,
    first: i32,
    page_anchor: Option<Element>,
    offset: f32,
    scroll_anchor: Option<(Element, f32)>,
    selected: Option<Element>,
    bar: Scrollbar,
    next: IconButton,
    back: IconButton,
    resize: Option<Resize>,
    resize_room: Option<Rect>,
    dirty: bool,
}

fn find(element: &Element, all: &[Element]) -> Option<usize> {
    all.iter().position(|other| other.is(element))
}

/// `getFirstItemIndexForValidPage`.
fn page_start(first: i32, items: i32, per_page: i32) -> i32 {
    if items == 0 || per_page == 0 { 0 } else { (first.max(0) / per_page * per_page).min((items - 1) / per_page * per_page) }
}

impl Panel {
    /// An empty one that isn't anywhere yet.
    pub fn new(settings: Settings) -> Self {
        let arrow = |name| IconButton::new(Arc::new(Sprite::new(name, 9, 7)) as Picture);
        Self {
            settings,
            elements: Arc::new([]),
            room: None,
            blocked: Vec::new(),
            mouse: None,
            layout: Layout::default(),
            active: false,
            slots: Vec::new(),
            row_offset: 0,
            first: 0,
            page_anchor: None,
            offset: 0.0,
            scroll_anchor: None,
            selected: None,
            bar: Scrollbar::default(),
            next: arrow("jei:icons/arrow_next_v2"),
            back: arrow("jei:icons/arrow_previous_v2"),
            resize: None,
            resize_room: None,
            dirty: false,
        }
    }

    // What is in it and where it is.

    /// Everything that is in the list.
    pub fn elements(&self) -> &Arc<[Element]> {
        &self.elements
    }
    /// Puts other things in it. They get their places when it is laid out again.
    pub fn set_elements(&mut self, elements: Arc<[Element]>) {
        self.elements = elements;
        self.dirty = true;
    }
    /// `updateBounds` and `updateLayoutKeepingPageAnchorVisible`: the list goes in `room`, around
    /// what is `blocked`, and still shows what it showed.
    pub fn place(&mut self, room: Rect, blocked: Vec<Rect>, mouse: Option<[i32; 2]>) {
        let anchor = self.anchor();
        self.room = Some(room);
        self.blocked = blocked;
        self.mouse = mouse;
        self.dirty = false;
        let layout = Layout::new(&self.settings, room, &self.blocked, self.count());
        if layout.has_room() {
            self.layout = layout;
            self.active = true;
        } else {
            self.clear();
        }
        self.make_slots(0);
        self.place_parts();
        self.show_anchor(anchor.as_ref());
    }
    fn place_parts(&mut self) {
        self.bar.area = self.layout.scrollbar;
        if self.bar.area.is_empty() {
            self.bar.stop();
        }
        let navigation = self.layout.navigation;
        let side = navigation.h.min(navigation.w / 2);
        self.back.area = navigation.keep_left(side);
        self.next.area = navigation.keep_right(side);
    }
    fn clear(&mut self) {
        self.resize = None;
        self.layout = Layout::default();
        self.active = false;
    }
    /// `close`: it isn't on the screen any more.
    pub fn close(&mut self) {
        self.clear();
        self.make_slots(0);
        self.place_parts();
        self.room = None;
    }
    /// Where it can grow to, when that isn't where it is laid out. Then it stands on the bottom.
    pub fn set_resize_room(&mut self, room: Rect) {
        self.resize_room = Some(room);
    }
    fn make_slots(&mut self, row_offset: i32) {
        self.row_offset = row_offset;
        self.slots = layout::slots(self.layout.grid, &self.blocked, self.mouse, row_offset).into_iter().map(|(area, blocked)| Slot { area, blocked, element: None }).collect();
    }
    /// `IngredientListRenderer.set`.
    fn fill(&mut self, first: i32, row_offset: i32) {
        if self.row_offset != row_offset {
            self.make_slots(row_offset);
        }
        let elements = self.elements.clone();
        let mut left = elements.get(first.max(0) as usize..).unwrap_or(&[]).iter().filter(|element| element.is_visible());
        for slot in &mut self.slots {
            slot.element = if slot.blocked { None } else { left.next().cloned() };
        }
        let more = self.pages() > 1;
        self.next.active = more;
        self.back.active = more;
    }

    /// `hasRoom`.
    pub fn has_room(&self) -> bool {
        self.active
    }
    /// Where all of it is.
    pub fn layout(&self) -> &Layout {
        &self.layout
    }
    /// Every place, also those that can't be used.
    pub fn slots(&self) -> &[Slot] {
        &self.slots
    }
    fn free_slots(&self) -> impl Iterator<Item = &Slot> {
        self.slots.iter().filter(|slot| !slot.blocked)
    }
    /// What is in sight.
    pub fn visible(&self) -> impl Iterator<Item = &Element> {
        self.free_slots().filter_map(|slot| slot.element.as_ref())
    }
    fn count(&self) -> i32 {
        self.elements.len() as i32
    }
    fn columns(&self) -> i32 {
        self.layout.grid.w / SLOT
    }
    fn rows(&self) -> i32 {
        self.layout.grid.h / SLOT
    }
    fn per_page(&self) -> i32 {
        if self.active { self.layout.free } else { 0 }
    }

    // Which part of it is in sight.

    /// `getPageAnchorElement`: what has to stay in sight when the list changes.
    fn anchor(&mut self) -> Option<Element> {
        if self.settings.scrolls() {
            if self.scroll_anchor.as_ref().is_some_and(|anchor| find(&anchor.0, &self.elements).is_none()) {
                self.scroll_anchor = None;
            }
            return self.scroll_anchor.as_ref().map(|anchor| anchor.0.clone());
        }
        if self.page_anchor.as_ref().is_some_and(|anchor| find(anchor, &self.elements).is_none()) {
            self.page_anchor = None;
        }
        self.page_anchor.clone().or_else(|| self.visible().next().cloned())
    }
    /// `setPageAnchorElement`.
    pub fn set_anchor(&mut self, element: &Element) {
        if self.settings.scrolls() {
            self.scroll_anchor = Some((element.clone(), self.height_of(element)));
        } else {
            self.page_anchor = Some(element.clone());
        }
    }
    /// The player looks something up from the list: that stays in sight, with pages and with a bar.
    pub fn keep(&mut self, element: &Element) {
        if element.is_visible() {
            self.page_anchor = Some(element.clone());
            self.scroll_anchor = Some((element.clone(), self.height_of(element)));
        }
    }
    /// `getScrollAnchorPositionY`: how far down the list it is, from 0 to 1.
    fn height_of(&self, element: &Element) -> f32 {
        let Some(at) = find(element, &self.elements) else { return 0.0 };
        let height = self.layout.grid.h;
        if self.columns() == 0 || self.rows() == 0 || height == 0 {
            return 0.0;
        }
        let scrolled = if self.settings.smooth { self.pixels() } else { scroll::first_row(self.hidden_rows(), self.offset) * SLOT };
        ((at as i32 / self.columns() * SLOT - scrolled) as f32 / height as f32).clamp(0.0, 1.0)
    }
    /// `updateLayoutKeepingPageAnchorVisible`.
    fn show_anchor(&mut self, anchor: Option<&Element>) {
        let at = anchor.and_then(|anchor| find(anchor, &self.elements)).map(|at| at as i32);
        if !self.settings.scrolls() {
            self.first = page_start(at.unwrap_or(-1), self.count(), self.per_page());
            self.fill(self.first, 0);
            return;
        }
        self.offset = match (at, anchor) {
            (Some(at), Some(anchor)) => {
                let height = self.scroll_anchor.as_ref().filter(|kept| kept.0.is(anchor)).map_or(0.0, |kept| kept.1);
                self.offset_showing(at, height)
            }
            _ => self.valid(self.offset),
        };
        self.fill_scrolled();
    }
    /// `getScrollOffsetYKeepingAnchorVisible`.
    fn offset_showing(&self, at: i32, height: f32) -> f32 {
        let (hidden, columns, rows) = (self.hidden_rows(), self.columns(), self.rows());
        if hidden == 0 || columns == 0 || rows == 0 {
            return 0.0;
        }
        let row = at / columns;
        // Java's clamp throws when the least is more than the most. That can't be here: the row is in the list.
        let between = |value: i32, least: i32, most: i32| value.max(least).min(most);
        if self.settings.smooth {
            let hidden = self.hidden_pixels();
            if hidden == 0 {
                return 0.0;
            }
            let (top, visible) = (row * SLOT, self.layout.grid.h);
            let wanted = top - scroll::round(height * visible as f32);
            return between(wanted, (top - (visible - SLOT)).max(0), hidden.min(top)) as f32 / hidden as f32;
        }
        let wanted = row - scroll::round(height * rows as f32).clamp(0, rows - 1);
        between(wanted, (row - rows + 1).max(0), hidden.min(row)) as f32 / hidden as f32
    }
    fn hidden_rows(&self) -> i32 {
        scroll::hidden_rows_of(self.count(), self.columns(), self.rows(), self.per_page())
    }
    fn hidden_pixels(&self) -> i32 {
        (self.hidden_rows() * SLOT - self.layout.grid.h.max(0) % SLOT).max(0)
    }
    fn hidden(&self) -> i32 {
        if self.settings.smooth { self.hidden_pixels() } else { self.hidden_rows() }
    }
    fn amount(&self) -> Amount {
        Amount { visible: if self.settings.smooth { self.layout.grid.h } else { self.rows() }, hidden: self.hidden() }
    }
    fn valid(&self, offset: f32) -> f32 {
        if self.hidden_rows() == 0 { 0.0 } else { offset.clamp(0.0, 1.0) }
    }
    /// `getSmoothScrollPixelOffset`.
    fn pixels(&self) -> i32 {
        let hidden = self.hidden_pixels();
        scroll::round(hidden as f32 * self.offset).clamp(0, hidden)
    }
    fn offset_of_row(&self, row: i32) -> f32 {
        let (row, hidden) = if self.settings.smooth { (row * SLOT, self.hidden_pixels()) } else { (row, self.hidden_rows()) };
        if hidden == 0 { 0.0 } else { (row as f32 / hidden as f32).clamp(0.0, 1.0) }
    }
    fn first_row(&self) -> i32 {
        if self.settings.smooth { self.pixels() / SLOT } else { scroll::first_row(self.hidden_rows(), self.offset) }
    }
    /// `updateGridFromScrollState`.
    fn fill_scrolled(&mut self) {
        let last = scroll::last_first_item(self.count(), self.columns(), self.rows(), self.per_page());
        let first = (self.first_row() * self.columns()).min(last);
        if self.settings.smooth {
            self.fill(first, self.pixels() % SLOT);
        } else {
            self.fill(if self.offset >= 1.0 { last } else { first }, 0);
        }
    }
    fn first_is_anchor(&mut self) {
        let first = self.visible().next().cloned();
        if let Some(first) = first {
            self.scroll_anchor = Some((first.clone(), self.height_of(&first)));
        }
    }
    /// `updateScrollOffset`.
    fn scroll_to(&mut self, offset: f32) -> bool {
        let offset = self.valid(offset);
        if offset.total_cmp(&self.offset).is_eq() {
            return false;
        }
        self.scroll_anchor = None;
        self.offset = offset;
        self.fill_scrolled();
        if !self.settings.smooth {
            self.first_is_anchor();
        }
        true
    }
    /// `updateLayoutStartingAt`.
    fn start_at(&mut self, first: i32) {
        if self.settings.scrolls() {
            self.scroll_anchor = None;
            self.offset = self.valid(self.offset_of_row(if self.columns() > 0 { first / self.columns() } else { 0 }));
            self.fill_scrolled();
            if !self.settings.smooth {
                self.first_is_anchor();
            }
            return;
        }
        self.page_anchor = None;
        self.first = page_start(first, self.count(), self.per_page());
        self.fill(self.first, 0);
        let anchor = self.visible().next().or_else(|| self.elements.get(self.first as usize)).cloned();
        self.page_anchor = anchor;
    }
    /// `updateLayoutToFirstPage`.
    pub fn to_start(&mut self) {
        self.start_at(0);
    }
    /// `getPageCount`.
    pub fn pages(&self) -> i32 {
        if self.settings.scrolls() { self.hidden_rows() + 1 } else { layout::pages(self.count(), self.per_page()) }
    }
    /// `getPageNumber`: the first is 0.
    pub fn page(&self) -> i32 {
        if self.settings.scrolls() {
            return self.first_row();
        }
        let per_page = self.per_page();
        if per_page == 0 { 0 } else { page_start(self.first, self.count(), per_page) / per_page }
    }
    /// `nextPage`: after the last page comes the first one. False when nothing changed.
    pub fn next_page(&mut self) -> bool {
        if self.settings.scrolls() {
            return self.scroll_rows(self.rows());
        }
        if self.pages() <= 1 {
            return false;
        }
        let next = self.first + self.per_page();
        self.start_at(if next >= self.count() { 0 } else { next });
        true
    }
    /// `previousPage`.
    pub fn previous_page(&mut self) -> bool {
        if self.settings.scrolls() {
            return self.scroll_rows(-self.rows());
        }
        if self.pages() <= 1 {
            return false;
        }
        let per_page = self.per_page();
        let page = match self.first / per_page {
            0 if self.count() % per_page == 0 => self.count() / per_page - 1,
            0 => self.count() / per_page,
            page => page - 1,
        };
        self.start_at(page * per_page);
        true
    }
    /// `scrollByRows`.
    pub fn scroll_rows(&mut self, rows: i32) -> bool {
        self.settings.scrolls() && self.hidden() > 0 && rows != 0 && self.scroll_to(self.offset_of_row(self.first_row() + rows))
    }
    /// `scrollByPixels`.
    pub fn scroll_pixels(&mut self, pixels: f64) -> bool {
        let hidden = self.hidden_pixels();
        self.settings.scrolls() && hidden > 0 && pixels != 0.0 && self.scroll_to(self.offset + (pixels / f64::from(hidden)) as f32)
    }
    /// The wheel turned over it. True when it was for the list.
    pub fn wheel(&mut self, mouse: [f64; 2], turn: f64, rate: i32) -> bool {
        if !self.is_over(mouse) {
            return false;
        }
        if !self.settings.scrolls() {
            return if turn < 0.0 { self.next_page() } else { turn > 0.0 && self.previous_page() };
        }
        let hidden = self.hidden();
        if hidden == 0 {
            return false;
        }
        let by = (turn * if self.settings.smooth { f64::from(rate) } else { 1.0 } / f64::from(hidden)) as f32;
        if by == 0.0 {
            return false;
        }
        self.scroll_to(self.offset - by);
        true
    }
    /// `getPageElements`: what is on this page, also what is dragged.
    pub fn page_elements(&self) -> &[Element] {
        let first = if self.settings.scrolls() { self.first_row() * self.columns() } else { self.first }.clamp(0, self.count());
        &self.elements[first as usize..(first + self.per_page()).min(self.count()) as usize]
    }

    // The mouse.

    fn is_blocked(&self, mouse: [f64; 2]) -> bool {
        self.blocked.iter().any(|area| area.contains(mouse[0], mouse[1]))
    }
    /// `isMouseOver`: on the list, or on an edge that can be dragged.
    pub fn is_over(&self, mouse: [f64; 2]) -> bool {
        self.active && (self.layout.background.contains(mouse[0], mouse[1]) || self.edges(mouse).any()) && !self.is_blocked(mouse)
    }
    /// Whether the mouse is on the places.
    pub fn is_over_grid(&self, mouse: [f64; 2]) -> bool {
        self.layout.grid.contains(mouse[0], mouse[1]) && !self.is_blocked(mouse)
    }
    fn vertical(&self) -> VerticalAlignment {
        if self.resize_room.is_some() { VerticalAlignment::Bottom } else { self.settings.vertical }
    }
    fn edges(&self, mouse: [f64; 2]) -> Edges {
        if !crate::config::get().input.gui_resize || !self.active || self.is_blocked(mouse) || self.mouse == Some([mouse[0] as i32, mouse[1] as i32]) {
            return Edges::default();
        }
        let area = self.layout.background;
        let area = if self.settings.has_background() || area.is_empty() { area } else { area.expand(Edges::SIZE) };
        Edges::at(area, mouse).without(self.settings.horizontal, self.vertical())
    }
    /// Whether the mouse is for the edge, and not for what is on the list.
    pub fn is_resizing(&self, mouse: [f64; 2]) -> bool {
        self.resize.is_some() || self.edges(mouse).any()
    }
    /// What the mouse points at.
    pub fn slot_under(&self, mouse: [f64; 2]) -> Option<&Slot> {
        if !self.active || self.is_resizing(mouse) {
            return None;
        }
        self.slot_on_grid(mouse)
    }
    fn slot_on_grid(&self, mouse: [f64; 2]) -> Option<&Slot> {
        if !self.is_over_grid(mouse) {
            return None;
        }
        self.free_slots().find(|slot| slot.element.is_some() && slot.area.contains(mouse[0], mouse[1]))
    }
    /// A press on an edge.
    pub fn press_edge(&mut self, input: &Input) -> Option<Part> {
        let edges = if input.is_left() { self.edges(input.mouse) } else { Edges::default() };
        if !edges.any() {
            return None;
        }
        let (grid, behind) = (self.layout.grid, self.layout.background);
        let room = self.resize_room.or(self.room).unwrap_or_default();
        let most = |room: i32, behind: i32, grid: i32| (room - 2 * layout::MARGIN - (behind - grid)).max(0);
        self.resize = Some(Resize { drag: Resizing { edges, start: input.mouse, size: [grid.w, grid.h] }, most: [most(room.w, behind.w, grid.w), most(room.h, behind.h, grid.h)], columns: self.settings.columns.1, rows: self.settings.rows.1 });
        Some(Part::Edge)
    }
    /// A press on the scroll bar or the arrows.
    pub fn press(&mut self, input: &Input) -> Option<Part> {
        if !self.active {
            return None;
        }
        if input.is_left()
            && self.settings.scrolls()
            && let Some(offset) = self.bar.start(input.mouse, self.amount(), self.offset)
        {
            if self.hidden() > 0 {
                self.scroll_to(offset);
            }
            return Some(Part::Bar);
        }
        if self.next.press(input, false) {
            return Some(Part::Next);
        }
        self.back.press(input, false).then_some(Part::Back)
    }
    /// The mouse moved while the left button holds a part. An edge says how many columns and rows
    /// the list should have at most.
    pub fn drag(&mut self, part: Part, mouse: [f64; 2]) -> Option<[i32; 2]> {
        match part {
            Part::Bar => {
                if let Some(offset) = self.bar.drag(mouse[1], self.amount(), self.offset).filter(|_| self.hidden() > 0) {
                    self.scroll_to(offset);
                }
                None
            }
            Part::Edge => {
                let resize = self.resize.as_ref()?;
                let settings = &self.settings;
                let (columns, rows) = (settings.columns, settings.rows);
                let centered = [settings.horizontal == HorizontalAlignment::Center, self.vertical() == VerticalAlignment::Center];
                let size = resize.drag.size_at(mouse, centered, [columns.0 * SLOT, rows.0 * SLOT], resize.most);
                let slots = |size: i32| scroll::round(size as f32 / SLOT as f32);
                // As big as it was at the start: then the setting stays as it was too.
                let side = |held: bool, now: i32, then: i32, first: i32, least: i32, most: i32| {
                    let wanted = if held { slots(now).clamp(least, most) } else { first };
                    if wanted == slots(then) { first } else { wanted }
                };
                let edges = resize.drag.edges;
                let most_rows = if self.resize_room.is_some() { 7 } else { 100 };
                Some([side(edges.horizontal(), size[0], resize.drag.size[0], resize.columns, columns.0, 100), side(edges.vertical(), size[1], resize.drag.size[1], resize.rows, rows.0, most_rows)])
            }
            Part::Next | Part::Back => None,
        }
    }
    /// The player lets go of a part.
    pub fn release(&mut self, cx: &Context, part: Part, input: &Input) {
        match part {
            Part::Next => {
                if self.next.release(cx, input) {
                    self.next_page();
                }
            }
            Part::Back => {
                if self.back.release(cx, input) {
                    self.previous_page();
                }
            }
            Part::Bar | Part::Edge => self.cancel(part),
        }
    }
    /// Something came in between.
    pub fn cancel(&mut self, part: Part) {
        match part {
            Part::Edge => self.resize = None,
            Part::Bar => self.bar.stop(),
            Part::Next => self.next.cancel(),
            Part::Back => self.back.cancel(),
        }
    }
    /// Where the arrows are: the next page and the one before.
    pub fn arrows(&self) -> [Rect; 2] {
        [self.next.area, self.back.area]
    }
    /// Shows the arrows as if they are held.
    pub fn force_arrows(&mut self, next: bool, back: bool) {
        self.next.forced = next;
        self.back.forced = back;
    }

    // The keyboard.

    /// `getFocusedSlot`: the place the keyboard is on.
    pub fn focused(&self) -> Option<&Slot> {
        let selected = self.selected.as_ref().filter(|element| element.is_visible())?;
        self.free_slots().find(|slot| slot.element.as_ref().is_some_and(|element| element.is(selected)))
    }
    fn focused_index(&self) -> Option<i32> {
        let slot = self.focused()?.area;
        self.slots.iter().position(|other| other.area == slot).map(|at| at as i32)
    }
    /// The keyboard goes to the list, or leaves it. False when there is nothing to go to.
    pub fn set_focused(&mut self, focused: bool) -> bool {
        if !focused {
            self.selected = None;
            return false;
        }
        if self.focused().is_none() {
            let first = self.visible().next().cloned();
            self.selected = first;
        }
        self.show_focused();
        self.focused().is_some()
    }
    /// `selectKeyboardIngredient`: puts the keyboard on this, when it is in the list.
    pub fn select(&mut self, element: &Element) -> bool {
        if find(element, &self.elements).is_none() {
            return false;
        }
        self.show_anchor(Some(element));
        self.selected = Some(element.clone());
        self.focused().is_some()
    }
    /// `navigate`: up and down are a row, left and right one place.
    pub fn navigate(&mut self, key: Step) -> bool {
        let Some(mut current) = self.focused_index() else { return false };
        let columns = self.columns();
        let (step, cross) = match key {
            Step::Up => (-columns, true),
            Step::Down => (columns, true),
            Step::Left => (-1, false),
            Step::Right => (1, false),
            Step::Next => (1, true),
            Step::Previous => (-1, true),
        };
        let mut moved = self.step(current, step, cross);
        if !moved && cross && self.turn(step.signum()) {
            let mut edge = if step < 0 { self.slots.len() as i32 } else { -step };
            if step.abs() > 1 {
                edge += current % columns;
            }
            current = self.focused_index().unwrap_or(edge);
            moved = self.step(current, step, cross);
        }
        self.show_focused();
        moved
    }
    fn step(&mut self, current: i32, step: i32, cross: bool) -> bool {
        let filled: Vec<_> = self.slots.iter().map(|slot| !slot.blocked && slot.element.is_some()).collect();
        let Some(next) = layout::next_slot(&filled, self.columns(), current, step, cross) else { return false };
        self.selected = self.slots[next].element.clone();
        true
    }
    fn turn(&mut self, direction: i32) -> bool {
        if self.settings.scrolls() {
            return self.scroll_rows(direction);
        }
        if direction > 0 { self.page() + 1 < self.pages() && self.next_page() } else { self.page() > 0 && self.previous_page() }
    }
    fn show_focused(&mut self) {
        let Some(slot) = self.focused().map(|slot| slot.area) else { return };
        let grid = self.layout.grid;
        if slot.y < grid.y {
            self.scroll_pixels((slot.y - grid.y).into());
        } else if slot.bottom() > grid.bottom() {
            self.scroll_pixels((slot.bottom() - grid.bottom()).into());
        }
    }

    // Drawing.

    /// `IngredientGridBackgroundRenderer`: what is behind the list. `kind` is `ingredient` or `bookmark`.
    pub fn draw_background(&self, draw: &mut dyn DrawContext, kind: &str) {
        let area = self.layout.background;
        if !self.active || !self.settings.has_background() || area.is_empty() {
            return;
        }
        let background = crate::api::Scalable::new(&format!("jei:{kind}_list_background_v2"));
        if self.settings.background == BackgroundStyle::BorderOnly {
            let sides = area.crop_top(layout::BORDER).crop_bottom(layout::BORDER);
            for part in [area.keep_top(layout::BORDER), area.keep_bottom(layout::BORDER), sides.keep_left(layout::BORDER), sides.keep_right(layout::BORDER)] {
                if !part.is_empty() {
                    clipped(draw, part, |draw| background.draw(draw, area));
                }
            }
            return;
        }
        background.draw(draw, area);
        crate::api::Scalable::new(&format!("jei:{kind}_list_slot_background_v2")).draw(draw, self.layout.slot_background);
        let near: Vec<_> = self.blocked.iter().filter(|other| !other.is_empty() && other.intersects(&area)).collect();
        if !near.is_empty() {
            clipped(draw, area, |draw| near.iter().for_each(|other| crate::api::Scalable::new("jei:exclusion_area_shadow").draw(draw, other.expand(4))));
        }
    }
    /// `drawForeground`. `deletes`: a click would throw away what the player holds, so nothing lights
    /// up. `hidden` says what the player hid, while that is being chosen.
    pub fn draw(&self, cx: &Context, draw: &mut dyn DrawContext, mouse: [f64; 2], deletes: bool, hidden: Option<&dyn Fn(&Element) -> [bool; 2]>) {
        if !self.active {
            return;
        }
        let grid = self.layout.grid;
        if self.row_offset > 0 || grid.h % SLOT != 0 {
            clipped(draw, grid, |draw| self.draw_slots(cx, draw, mouse, deletes, hidden));
        } else {
            self.draw_slots(cx, draw, mouse, deletes, hidden);
        }
        self.bar.cursor(draw, mouse, self.amount());
        self.bar.draw(draw, self.amount(), if self.hidden() > 0 { self.offset } else { 0.0 });
        self.draw_navigation(cx, draw, mouse);
        self.resize.as_ref().map_or_else(|| self.edges(mouse), |resize| resize.drag.edges).cursor(draw);
    }
    fn draw_slots(&self, cx: &Context, draw: &mut dyn DrawContext, mouse: [f64; 2], deletes: bool, hidden: Option<&dyn Fn(&Element) -> [bool; 2]>) {
        if self.settings.background == BackgroundStyle::Grid {
            for slot in self.free_slots() {
                Scalable::new("jei:slot").draw(draw, slot.area);
            }
        }
        let lit = self.focused().or_else(|| if deletes { None } else { self.slot_on_grid(mouse) }).map(|slot| slot.area.expand(4).f32());
        if let Some(area) = lit {
            Scalable::new("container/slot_highlight_back").draw_at(draw, area);
        }
        let filled = || self.free_slots().filter_map(|slot| slot.element.as_ref().map(|element| (slot.area.x + 1, slot.area.y + 1, element)));
        if let Some(hidden) = hidden {
            for (x, y, element) in filled() {
                let [single, wildcard] = hidden(element);
                let (single, wildcard) = (single.then(|| colors::get(GuiColor::HiddenIngredient)), wildcard.then(|| colors::get(GuiColor::HiddenWildcard)));
                if let Some(top) = wildcard.or(single) {
                    draw.fill([x as f32, y as f32, 16.0, 8.0], top);
                }
                if let Some(bottom) = single.or(wildcard) {
                    draw.fill([x as f32, (y + 8) as f32, 16.0, 8.0], bottom);
                }
            }
        }
        for (x, y, element) in filled() {
            cx.jei.ingredients().draw(cx.host, draw, &element.ingredient, x as f32, y as f32, RenderContext::Ingredient);
        }
        for (x, y, element) in filled() {
            if let Some((page, ..)) = element.bookmark().and_then(|bookmark| bookmark.recipe())
                && let Some(icon) = cx.jei.recipes().icon(cx, page)
            {
                crate::api::half(cx, draw, &*icon, (x + 8) as f32, (y + 8) as f32);
            }
        }
        if let Some(area) = lit {
            Scalable::new("container/slot_highlight_front").draw_at(draw, area);
        }
    }
    /// `PageNavigation.draw`.
    fn draw_navigation(&self, cx: &Context, draw: &mut dyn DrawContext, mouse: [f64; 2]) {
        draw_pages(cx, draw, mouse, self.layout.navigation, &format!("{}/{}", self.page() + 1, self.pages()), &self.next, &self.back);
    }
}

/// Where the keyboard goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// A row up.
    Up,
    /// A row down.
    Down,
    /// One to the left, in the same row.
    Left,
    /// One to the right, in the same row.
    Right,
    /// One further: Tab.
    Next,
    /// One back: Shift and Tab.
    Previous,
}

/// The cases of `IngredientGridWithNavigationControllerTest` and `IngredientGridPageStateTest`.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Lists, NavigationMode};
    use crate::list::element::{Bookmark, Kept};

    const UP: f64 = 1.0;
    const DOWN: f64 = -1.0;

    /// Bookmarks, because those can be out of sight.
    fn elements(count: usize) -> Vec<Element> {
        let one = |at: usize| Element::bookmarked(Arc::new(Bookmark::new(crate::testing::word("x"), Kept::Ingredient(at.to_string()))));
        (0..count).map(one).collect()
    }

    impl Panel {
        fn test(columns: i32, rows: i32, items: usize, scrolls: bool, smooth: bool) -> Self {
            let lists = Lists { navigation_mode: if scrolls { NavigationMode::Scrolling } else { NavigationMode::Paged }, ..Lists::default() };
            let mut settings = Settings::ingredients(&crate::config::Config { lists, ..Default::default() });
            settings.smooth = smooth;
            let mut panel = Self::new(settings);
            panel.elements = elements(items).into();
            panel.grid(columns, rows, 0);
            panel.to_start();
            panel
        }
        fn grid(&mut self, columns: i32, rows: i32, more: i32) {
            let grid = Rect::new(0, 0, columns * SLOT, rows * SLOT + more);
            let blocked = self.blocked.iter().map(|area| area.w * area.h / SLOT / SLOT).sum::<i32>();
            self.layout = Layout { grid, background: grid, free: columns * ((grid.h + SLOT - 1) / SLOT) - blocked, ..Layout::default() };
            self.active = true;
            self.make_slots(0);
        }
        fn again(&mut self) {
            let anchor = self.anchor();
            self.show_anchor(anchor.as_ref());
        }
        /// The first in sight, how far down the list is moved, and the page.
        fn state(&self) -> (i32, i32, i32) {
            let first = self.visible().next().and_then(|element| find(element, &self.elements)).map_or(-1, |at| at as i32);
            (first, self.row_offset, self.page())
        }
    }

    #[test]
    fn a_page_begins_where_the_original_begins_it() {
        for (first, items, per_page, start) in [(17, 23, 10, 10), (-1, 23, 10, 0), (17, 23, 0, 0), (40, 23, 10, 20), (30, 0, 10, 0)] {
            assert_eq!(page_start(first, items, per_page), start);
        }
    }

    #[test]
    fn pages_turn_around_at_the_ends() {
        let mut one = Panel::test(3, 1, 3, false, false);
        assert!(!one.next_page() && !one.previous_page() && !one.wheel([1.0, 1.0], UP, 9) && !one.wheel([1.0, 1.0], DOWN, 9));
        let mut panel = Panel::test(3, 1, 7, false, false);
        assert!(!panel.wheel([100.0, 1.0], DOWN, 9) && !panel.wheel([1.0, 1.0], 0.0, 9));
        assert!(panel.wheel([1.0, 1.0], DOWN, 9));
        assert_eq!(panel.state(), (3, 0, 1));
        assert!(panel.wheel([1.0, 1.0], UP, 9));
        assert_eq!(panel.state(), (0, 0, 0));
        assert!(panel.previous_page());
        assert_eq!(panel.state(), (6, 0, 2));
        assert!(panel.next_page());
        assert_eq!(panel.state(), (0, 0, 0));
        // Exactly full pages: the last one is not an empty one.
        let mut full = Panel::test(3, 1, 6, false, false);
        assert!(full.previous_page());
        assert_eq!(full.state(), (3, 0, 1));
        // Closed and opened again.
        panel.next_page();
        panel.close();
        panel.grid(3, 1, 0);
        panel.again();
        assert_eq!(panel.state(), (3, 0, 1));
    }

    #[test]
    fn a_bar_scrolls_rows() {
        let mut panel = Panel::test(3, 1, 7, true, false);
        assert!(!panel.previous_page());
        assert!(panel.wheel([1.0, 1.0], DOWN, 9));
        assert_eq!(panel.state(), (3, 0, 1));
        panel.scroll_to(1.0);
        assert!(panel.wheel([1.0, 1.0], DOWN, 9));
        assert_eq!(panel.state(), (6, 0, 2));
        let mut fast = Panel::test(3, 1, 15, true, false);
        assert!(fast.wheel([1.0, 1.0], 2.0 * DOWN, 9));
        assert_eq!(fast.state(), (6, 0, 2));
        // Opened again in a bigger window.
        let mut panel = Panel::test(3, 3, 30, true, false);
        panel.scroll_to(3.0 / 7.0);
        panel.close();
        panel.grid(3, 5, 0);
        panel.again();
        assert_eq!(panel.state(), (9, 0, 3));
    }

    #[test]
    fn a_smooth_bar_scrolls_pixels() {
        let mut panel = Panel::test(3, 1, 9, true, true);
        assert!(panel.wheel([1.0, 1.0], DOWN, 9));
        assert_eq!(panel.state(), (0, 9, 0));
        panel.scroll_to(1.0);
        assert!(panel.wheel([1.0, 1.0], DOWN, 9));
        assert_eq!(panel.state(), (6, 0, 2));
        // Room for two and a half rows.
        let mut panel = Panel::test(3, 2, 9, true, true);
        panel.grid(3, 2, 9);
        panel.to_start();
        panel.scroll_to(1.0);
        assert_eq!((panel.amount().hidden, panel.amount().visible), (9, 45));
        assert_eq!(panel.state(), (0, 9, 0));
    }

    #[test]
    fn the_last_ones_show_beside_something_in_the_way() {
        for (items, smooth, first) in [(50, false, 5), (100, false, 55), (100, true, 55)] {
            let mut panel = Panel::test(9, 6, items, true, smooth);
            panel.blocked = vec![Rect::new(0, 0, 9 * SLOT, SLOT)];
            panel.grid(9, 6, 0);
            panel.to_start();
            panel.scroll_to(1.0);
            assert_eq!(panel.state().0, first);
        }
    }

    #[test]
    fn what_the_player_used_stays_in_sight() {
        let mut panel = Panel::test(10, 10, 1000, true, false);
        panel.scroll_to(20.0 / 90.0);
        let clicked = panel.elements[210].clone();
        panel.keep(&clicked);
        panel.grid(10, 20, 0);
        panel.again();
        assert_eq!(panel.state().0, 190);
        // Nothing to stay with: the bar stays where it is.
        let mut panel = Panel::test(10, 5, 100, true, false);
        (panel.offset, panel.scroll_anchor) = (0.5, None);
        panel.again();
        assert_eq!(panel.offset, 0.5);
    }

    #[test]
    fn a_page_stays_while_a_bookmark_is_dragged() {
        let mut panel = Panel::test(3, 1, 4, false, false);
        panel.elements[3].bookmark().unwrap().set_visible(false);
        panel.next_page();
        assert_eq!((panel.first, panel.visible().count()), (3, 0));
        panel.again();
        assert_eq!((panel.first, panel.page()), (3, 1));

        let mut panel = Panel::test(3, 1, 7, false, false);
        panel.next_page();
        let mut all = panel.elements.to_vec();
        let (dragged, anchor) = (all.remove(1), panel.anchor().unwrap());
        all.insert(find(&anchor, &all).unwrap() + 1, dragged.clone());
        panel.elements = all.into();
        panel.set_anchor(&dragged);
        panel.again();
        assert_eq!((panel.first, panel.page()), (3, 1));
        panel.set_anchor(&anchor);
        panel.again();
        assert_eq!((panel.first, panel.page()), (0, 0));
    }

    #[test]
    fn a_page_has_also_what_is_out_of_sight() {
        let mut panel = Panel::test(3, 1, 7, false, false);
        let at = |panel: &Panel| (find(&panel.page_elements()[0], &panel.elements).unwrap(), panel.page_elements().len());
        panel.elements[0].bookmark().unwrap().set_visible(false);
        panel.elements[6].bookmark().unwrap().set_visible(false);
        panel.to_start();
        assert_eq!(at(&panel), (0, 3));
        panel.next_page();
        assert_eq!(at(&panel), (3, 3));
        panel.next_page();
        assert_eq!(at(&panel), (6, 1));
        for smooth in [false, true] {
            let mut panel = Panel::test(3, 2, 12, true, smooth);
            panel.next_page();
            assert_eq!(at(&panel), (6, 6));
        }
    }

    #[test]
    fn dragging_scrolls_little_by_little() {
        for smooth in [false, true] {
            let mut panel = Panel::test(3, 3, 30, true, smooth);
            assert!(!panel.scroll_pixels(-18.0));
            for _ in 0..if smooth { 3 } else { 1 } {
                assert!(panel.scroll_pixels(if smooth { 6.0 } else { 18.0 }));
                panel.again();
            }
            assert_eq!(panel.state().0, 3);
            assert_eq!(panel.row_offset, 0);
            assert!(panel.scroll_pixels(-18.0));
            assert_eq!(panel.state().0, 0);
            panel.scroll_to(1.0);
            assert!(!panel.scroll_pixels(18.0));
            assert_eq!(panel.state().0, 21);
        }
        assert!(!Panel::test(3, 3, 30, false, false).scroll_pixels(18.0));
    }

    #[test]
    fn arrow_keys_go_through_the_pages() {
        let at = |panel: &Panel| find(panel.selected.as_ref().unwrap(), &panel.elements).unwrap();
        let mut panel = Panel::test(3, 2, 14, false, false);
        assert!(!panel.navigate(Step::Down));
        assert!(panel.set_focused(true));
        assert!(!panel.navigate(Step::Left) && !panel.navigate(Step::Up));
        assert!(panel.navigate(Step::Right) && panel.navigate(Step::Down));
        assert_eq!(at(&panel), 4);
        assert!(panel.navigate(Step::Down));
        assert_eq!((at(&panel), panel.page()), (7, 1));
        assert!(panel.navigate(Step::Up));
        assert_eq!((at(&panel), panel.page()), (4, 0));
        assert!(panel.navigate(Step::Right) && !panel.navigate(Step::Right));
        assert!(panel.navigate(Step::Next));
        assert_eq!((at(&panel), panel.page()), (6, 1));
        assert!(panel.navigate(Step::Previous));
        assert_eq!((at(&panel), panel.page()), (5, 0));
        let mut panel = Panel::test(3, 2, 14, true, true);
        panel.set_focused(true);
        for row in 1..=3 {
            assert!(panel.navigate(Step::Down));
            assert_eq!(at(&panel), row * 3);
            let slot = panel.focused().unwrap().area;
            assert!(slot.y >= 0 && slot.bottom() <= 36, "{slot:?}");
        }
    }

    #[test]
    fn an_edge_is_dragged_by_whole_places() {
        let _turn = crate::testing::settings(|config| config.input.gui_resize = true);
        let mut panel = Panel::test(9, 5, 100, false, false);
        panel.settings.horizontal = HorizontalAlignment::Right;
        panel.settings.vertical = VerticalAlignment::Top;
        let grid = Rect::new(100, 50, 9 * SLOT, 5 * SLOT);
        panel.layout = Layout { grid, background: grid, free: 45, ..Layout::default() };
        panel.room = Some(Rect::new(0, 40, 270, 400));
        let press = |x: f64, y: f64| Input { pressed: crate::input::Pressed::Mouse(0), modifiers: Default::default(), mouse: [x, y] };
        assert_eq!(panel.press_edge(&press(200.0, 90.0)), None);
        assert_eq!(panel.press_edge(&press(grid.right() as f64, 90.0)), None);
        let (columns, rows) = (panel.settings.columns.1, panel.settings.rows.1);
        assert_eq!(panel.press_edge(&press(96.0, 90.0)), Some(Part::Edge));
        assert_eq!(panel.drag(Part::Edge, [60.0, 300.0]), Some([11, rows]));
        assert_eq!(panel.drag(Part::Edge, [96.0, 300.0]), Some([columns, rows]));
        assert_eq!(panel.drag(Part::Edge, [-500.0, 300.0]), Some([14, rows]));
        panel.cancel(Part::Edge);
        assert_eq!(panel.press_edge(&press(96.0, 142.0)), Some(Part::Edge));
        assert_eq!(panel.drag(Part::Edge, [96.0, 160.0]), Some([columns, 6]));
    }
}
