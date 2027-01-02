//! A book with a frame, `BookParentNodeScreen`, and in it the entries of a category that hang together,
//! `BookCategoryNodeScreen`.
use super::canvas::{Canvas, Rect, WHITE, color, multiply};
use super::lines::{self, View};
use super::room::{Dressed, Go, List, Room, word};
use super::side;
use super::tip;
use super::widget::{Clicked, Look, Paint, Press, Way, Widget, Widgets, round};
use crate::i18n;
use crate::looks;
use crate::marks::{Address, CategoryMark};
use crate::model::theme::{Connections, Sprite};
use crate::model::{Backdrop, Category, Entry, Locked, NamePlace};
use crate::shelf::{Eyes, Shows};
use mod_api::Text;
use std::sync::Arc;

const FRAME: i32 = 14;
const MOST_BUTTONS: i32 = 13;

/// The category that is open in the frame.
pub struct Map {
    pub id: String,
    /// `DummyBookCategoryNodeScreen`: only its background shows, its entries are in a list.
    pub is_empty: bool,
    scroll: [f32; 2],
    zoom: f32,
    to_zoom: f32,
    scrolling: bool,
}

impl Map {
    pub fn new(id: &str, is_empty: bool, mark: &CategoryMark) -> Map {
        let (scroll, zoom) = if is_empty { ([0.0; 2], 0.7) } else { (mark.scroll, mark.zoom) };
        Map { id: id.to_owned(), is_empty, scroll, zoom, to_zoom: zoom, scrolling: false }
    }

    pub fn save(&self, mark: &mut CategoryMark) {
        if !self.is_empty {
            mark.scroll = self.scroll;
            mark.zoom = self.to_zoom;
        }
    }
}

/// `EntryNameBox`.
struct NameBox {
    rect: Rect,
    text: [f32; 2],
}

pub struct Node {
    pub on: Dressed,
    pub widgets: Widgets,
    pub map: Option<Map>,
    first_button: i32,
    most_buttons: i32,
    overflow: bool,
}

impl Node {
    pub fn new(on: Dressed) -> Node {
        Node { on, widgets: Widgets::default(), map: None, first_button: 0, most_buttons: MOST_BUTTONS, overflow: false }
    }

    fn frame(size: [i32; 2]) -> [i32; 2] {
        [size[0] - 60, size[1] - 20]
    }

    /// `getInnerX` and so on.
    fn inner(size: [i32; 2]) -> Rect {
        let [wide, high] = Node::frame(size);
        [(size[0] - wide) / 2 + FRAME / 2, (size[1] - high) / 2 + FRAME / 2, wide - FRAME, high - FRAME]
    }

    /// `getDisplayableCategories`.
    fn categories<'a>(&'a self, eyes: &Eyes<'_>) -> Vec<&'a Category> {
        let mut all = self.on.book.categories_sorted();
        all.retain(|category| {
            let locked = self.on.book.locked_display(category);
            category.show_button && (eyes.sees_category(category) || locked == Locked::ShowAsLocked)
        });
        all
    }

    /// `init`.
    pub fn build(&mut self, room: &Room<'_>) {
        self.widgets.clear();
        let on = self.on.clone();
        let size = room.size;
        let [wide, high] = Node::frame(size);
        let layout = &on.book.theme.layout;
        let x = (size[0] - wide) / 2 - FRAME - 11;
        let y = (size[1] - high) / 2 - FRAME + 30 + layout.category_button[1];
        let width = (size[0] - wide) / 2 - 11 + 6;
        let height = on.looks.category_button(&on.book.theme).normal.height;
        let height = if height > 0 { height } else { 20 };
        let bottom = high + FRAME - 10 - 3;
        let all: Vec<(String, String)> = {
            let eyes = room.eyes(&on.book);
            self.categories(&eyes).iter().map(|category| (category.id.clone(), category.name.clone())).collect()
        };
        let count = all.len() as i32;
        self.most_buttons = ((bottom - y) / (height + 2)).clamp(1, MOST_BUTTONS);
        self.overflow = count > self.most_buttons;
        self.first_button = self.first_button.clamp(0, (count - self.most_buttons).max(0));
        let shown = all.into_iter().skip(self.first_button as usize).take(self.most_buttons as usize);
        for (number, (id, name)) in shown.enumerate() {
            let rect = [x, y + (height + 2) * number as i32, width, height];
            let look = Look::Category(id.clone());
            self.widgets.add(Widget::new(Press::Category(id), rect, Text::literal(""), look).tipped(word(&name)));
        }
        // The texts of these two are turned around in the original too. It never shows them, only the narrator says them.
        let mut scroll = |by: i32, y: i32, art, name: &str, active: bool| {
            let look = Look::Simple { art, hint: None };
            let mut widget = Widget::new(Press::ScrollCategories(by), [x + 8, y, 14, 10], word(name), look);
            widget.active = active;
            self.widgets.add(widget);
        };
        if self.first_button > 0 {
            scroll(-1, (size[1] - high) / 2 - 5, looks::CATEGORY_UP, i18n::BUTTON_NEXT, true);
        }
        if self.overflow {
            let more = count > self.first_button + self.most_buttons;
            scroll(1, bottom, looks::CATEGORY_DOWN, i18n::BUTTON_PREVIOUS, more);
        }
        let side_x = wide + FRAME * 2 + 2;
        let side_y = high + FRAME - 10 - 30 + layout.search_button[1];
        side::all(&mut self.widgets, &on, [side_x, side_y], y, layout.side_button_overlap);
    }

    // The mouse and the keyboard.

    pub fn click(&mut self, room: &mut Room<'_>, mouse: [f32; 2], button: i32) {
        self.click_entry(room, mouse.map(|side| side as i32));
        // The original also gives the same click to the buttons.
        let clicked = self.widgets.click(room, mouse, button);
        self.pressed(room, clicked);
    }

    fn pressed(&mut self, room: &mut Room<'_>, clicked: Clicked) -> bool {
        let Clicked::Pressed(press) = clicked else { return clicked == Clicked::Swallowed };
        match press {
            Press::Category(id) => room.go(Go::Category(id, Address::of(self.on.id(), None, None, -1))),
            Press::ScrollCategories(by) => self.scroll_buttons(room, by),
            Press::Search => room.go(Go::Show(List::Search)),
            Press::Bookmarks => room.go(Go::Show(List::Bookmarks)),
            Press::Unlocked => room.go(Go::Show(List::Unlocked)),
            Press::ReadAll => side::read_all(room, &self.on),
            _ => {}
        }
        true
    }

    fn scroll_buttons(&mut self, room: &Room<'_>, by: i32) {
        let count = self.categories(&room.eyes(&self.on.book)).len() as i32;
        let first = (self.first_button + by).clamp(0, (count - self.most_buttons).max(0));
        if first != self.first_button {
            self.first_button = first;
            self.build(room);
        }
    }

    /// `scrollCategoryButtonsIfHovered`.
    pub fn wheel_buttons(&mut self, room: &Room<'_>, mouse: [f32; 2], by: f64) -> bool {
        let on_them = |widget: &Widget| {
            matches!(widget.press, Press::Category(_) | Press::ScrollCategories(_))
                && widget.active
                && super::canvas::holds(widget.rect, mouse)
        };
        if !self.overflow || by == 0.0 || !self.widgets.all.iter().any(on_them) {
            return false;
        }
        self.scroll_buttons(room, if by > 0.0 { -1 } else { 1 });
        true
    }

    pub fn wheel(&mut self, room: &Room<'_>, mouse: [f32; 2], by: f64) {
        if self.wheel_buttons(room, mouse, by) {
            return;
        }
        let Some(map) = &mut self.map else { return };
        if by < 0.0 && map.to_zoom > 0.5 || by > 0.0 && map.to_zoom < 1.0 {
            map.to_zoom *= if by > 0.0 { 1.2 } else { 1.0 / 1.2 };
        }
        map.to_zoom = map.to_zoom.min(1.0);
    }

    pub fn drag(&mut self, button: i32, by: [f32; 2]) {
        let Some(map) = &mut self.map else { return };
        if button != 0 {
            map.scrolling = false;
            return;
        }
        if !std::mem::replace(&mut map.scrolling, true) {
            return;
        }
        let Some(category) = self.on.book.category(&map.id) else { return };
        for axis in 0..2 {
            let most = f64::from(category.max_scroll[axis]);
            let to = f64::from(map.scroll[axis]) - f64::from(by[axis]) * 1.5;
            map.scroll[axis] = to.min(most).max(-most) as f32;
        }
    }

    pub fn key(&mut self, room: &mut Room<'_>, key: &str, shift: bool) {
        match key {
            "key.keyboard.escape" if self.map.is_some() => room.go(Go::LeaveCategory),
            "key.keyboard.escape" => room.go(Go::LeaveBook),
            _ if room.is_inventory_key(key) => room.go(Go::CloseAll),
            "key.keyboard.tab" => self.widgets.tab(shift),
            "key.keyboard.enter" | "key.keyboard.keypad.enter" | "key.keyboard.space" => {
                let clicked = self.widgets.enter(room);
                self.pressed(room, clicked);
            }
            _ => {
                if let Some(way) = Way::of(key) {
                    self.widgets.arrow(way, room.size);
                }
            }
        }
    }

    fn click_entry(&mut self, room: &mut Room<'_>, mouse: [i32; 2]) {
        let Some(map) = self.map.as_ref().filter(|map| !map.is_empty) else { return };
        let all = self.shown(room);
        let offset = map.offset(room.size);
        let hit = |(entry, shows): &&(Arc<Entry>, Shows)| map.is_over(room, entry, *shows, offset, mouse);
        let found = all.iter().filter(hit).find(|(_, shows)| *shows == Shows::Unlocked);
        if let Some((entry, _)) = found {
            let to = Address::of(self.on.id(), Some(&entry.category), Some(&entry.id), -1);
            room.go(Go::Entry(entry.id.clone(), to));
        }
    }

    fn shown(&self, room: &Room<'_>) -> Vec<(Arc<Entry>, Shows)> {
        let book = &self.on.book;
        let Some(category) = self.map.as_ref().and_then(|map| book.category(&map.id)) else { return Vec::new() };
        let eyes = room.eyes(book);
        book.entries_of(category).map(|entry| (entry.clone(), eyes.shows(entry))).collect()
    }

    // Drawing.

    pub fn draw(&mut self, canvas: &mut Canvas<'_>, room: &Room<'_>, mouse: [i32; 2], keyboard: bool) {
        let on = self.on.clone();
        let eyes = room.eyes(&on.book);
        let elapsed = canvas.draw.game_time_delta_ticks();
        let marks = &*room.marks;
        let unread = |entry: Option<&str>, category: &str| marks.is_unread(on.id(), category, entry);
        let shown = self.shown(room);
        let selected = self.map.as_ref().map(|map| map.id.clone());
        let paint = Paint {
            on: &on,
            eyes: &eyes,
            unread: &unread,
            clock: room.clock,
            elapsed,
            font: "",
            selected: selected.as_deref(),
            open_tab: None,
            keyboard,
        };
        if let Some(map) = &mut self.map
            && let Some(category) = on.book.category(&map.id)
        {
            // The background still has the zoom of the picture before.
            map.background(canvas, category, room.size);
            if !map.is_empty {
                let more = map.to_zoom - map.zoom;
                let share = if room.settings.enable_smooth_zoom { (elapsed * (2.0 / 3.0)).min(1.0) } else { 1.0 };
                map.zoom = if share == 1.0 { map.to_zoom } else { map.zoom + share * more };
                let [x, y, wide, high] = Node::inner(room.size);
                canvas.clip(x, y, x + wide - 1, y + high - 1);
                map.entries(canvas, room, &paint, &shown, mouse);
                canvas.unclip();
            }
        }
        let read_tip = side::update(room, &on, &eyes, &mut self.widgets, mouse);
        let behind = |widget: &Widget| !matches!(widget.press, Press::ScrollCategories(_));
        self.widgets.draw(canvas, mouse, &paint, behind);
        if let Some(lines) = read_tip {
            let tip = tip::gathered(canvas, lines, mouse);
            canvas.tooltip(tip);
        }
        frame(canvas, &on, room.size);
        for widget in &self.widgets.all {
            widget.unread(canvas, &paint);
        }
        if let Some(map) = self.map.as_ref().filter(|map| !map.is_empty) {
            let offset = map.offset(room.size);
            for (entry, shows) in shown.iter().filter(|(_, shows)| *shows != Shows::Hidden) {
                if map.is_over(room, entry, *shows, offset, mouse) {
                    let tip = tip::gathered(canvas, self.tooltip(entry, *shows), mouse);
                    canvas.tooltip(tip);
                }
            }
        }
        self.widgets.draw(canvas, mouse, &paint, |widget| !behind(widget));
        canvas.no_hint();
    }

    fn tooltip(&self, entry: &Entry, shows: Shows) -> Vec<Text> {
        if shows == Shows::Locked {
            return entry.condition.tooltip(true, &|id| self.on.book.entry(id).map(|entry| entry.name.clone()));
        }
        let mut name = word(&entry.name);
        name.style.bold = Some(true);
        let description = (!entry.description.is_empty()).then(|| word(&entry.description));
        [name].into_iter().chain(description).collect()
    }
}

/// `renderFrame`.
fn frame(canvas: &mut Canvas<'_>, on: &Dressed, size: [i32; 2]) {
    let [wide, high] = Node::frame(size);
    let (x, y) = ((size[0] - wide) / 2, (size[1] - high) / 2);
    canvas.sprite_in(&on.looks.get(looks::FRAME), [x, y, wide, high]);
    let all = [
        (looks::FRAME_TOP, [x + wide / 2, y + 8]),
        (looks::FRAME_BOTTOM, [x + wide / 2, y + high - 10]),
        (looks::FRAME_LEFT, [x + 8, y + high / 2]),
        (looks::FRAME_RIGHT, [x + wide - 8, y + high / 2]),
    ];
    for (art, [x, y]) in all {
        let sprite = on.looks.get(art);
        let [wide, high] = canvas.pictures.size(canvas.host, &sprite);
        canvas.sprite(&sprite, x - wide / 2, y - high / 2);
    }
}

impl Map {
    fn offset(&self, size: [i32; 2]) -> [f32; 2] {
        let inner = Node::inner(size);
        [0, 1].map(|axis| inner[axis + 2] as f32 / 2.0 * (1.0 / self.zoom) - self.scroll[axis] / 2.0)
    }

    /// `getEntryNameBox`, counted from where entry 0, 0 is.
    fn name_box(&self, room: &Room<'_>, entry: &Entry, shows: Shows) -> Option<NameBox> {
        let style = &entry.name_style;
        if style.place == NamePlace::None || shows == Shows::Locked && !style.before_unlock {
            return None;
        }
        let long = room.host.text_width(&word(&entry.name)).unwrap_or_default();
        let high = 9 + 7 * 2 + 1;
        let [left, top] = entry.at.map(|side| side * 30 + 2);
        let middle = top + (26 - high) / 2;
        let (beside, above) = (2 + 26 + 5 + long + 5, long + 10);
        let (rect, x) = match style.place {
            NamePlace::Right => ([left - 2, middle, beside, high], left + 26 + 5),
            NamePlace::Left => {
                let x = left + 26 + 2 - beside;
                ([x, middle, beside, high], x + 5)
            }
            place => {
                let x = left + (26 - above) / 2;
                let y = if place == NamePlace::Top { top - high + 8 } else { top + 26 - 8 };
                ([x, y, above, high], x + 5)
            }
        };
        Some(NameBox { rect, text: [x as f32, rect[1] as f32 + (high - 9) as f32 / 2.0] })
    }

    fn is_over(&self, room: &Room<'_>, entry: &Entry, shows: Shows, offset: [f32; 2], mouse: [i32; 2]) -> bool {
        let inner = Node::inner(room.size);
        if (0..2).any(|axis| mouse[axis] < inner[axis] || mouse[axis] > inner[axis] + inner[axis + 2]) {
            return false;
        }
        let holds = |rect: Rect| {
            (0..2).all(|axis| {
                let from = ((rect[axis] as f32 + offset[axis]) * self.zoom) as i32;
                mouse[axis] >= from && mouse[axis] as f32 <= from as f32 + rect[axis + 2] as f32 * self.zoom
            })
        };
        let [x, y] = entry.at.map(|side| side * 30 + 2);
        holds([x, y, 26, 26]) || self.name_box(room, entry, shows).is_some_and(|name| holds(name.rect))
    }

    fn entries(
        &self,
        canvas: &mut Canvas<'_>,
        room: &Room<'_>,
        paint: &Paint<'_>,
        all: &[(Arc<Entry>, Shows)],
        mouse: [i32; 2],
    ) {
        let offset = self.offset(room.size);
        let theme = &paint.on.book.theme.nodes;
        let shows_of = |id: &str| all.iter().find(|(entry, _)| entry.id == id);
        let visible = || all.iter().filter(|(_, shows)| *shows != Shows::Hidden);
        if theme.connections == Connections::Direct {
            let mut found = Vec::new();
            for (entry, shows) in visible() {
                for parent in entry.parents.iter().filter(|parent| parent.line) {
                    // Only entries of this category are in `all`.
                    if let Some((from, from_shows)) = shows_of(&parent.entry).filter(|from| from.1 != Shows::Hidden) {
                        found.push((entry.at, *shows, from.at, *from_shows));
                    }
                }
            }
            let gui_scale = room.host.gui_scale().unwrap_or(1).max(1) as f32;
            let view = View { inner: Node::inner(room.size), offset, zoom: self.zoom, screen: room.size, gui_scale };
            lines::direct(canvas, &theme.lines, &view, room.clock, &found);
        }
        canvas.push();
        canvas.scale(self.zoom);
        canvas.shift(offset[0], offset[1]);
        if theme.connections == Connections::Sprite {
            for (entry, _) in visible() {
                for parent in &entry.parents {
                    if let Some((from, _)) = shows_of(&parent.entry).filter(|from| from.1 != Shows::Hidden) {
                        lines::pieces(canvas, paint.on, entry, parent, from);
                    }
                }
            }
        }
        for (entry, shows) in visible() {
            let hovered = self.is_over(room, entry, *shows, offset, mouse);
            self.entry(canvas, room, paint, entry, *shows, hovered);
        }
        canvas.pop();
    }

    fn entry(
        &self,
        canvas: &mut Canvas<'_>,
        room: &Room<'_>,
        paint: &Paint<'_>,
        entry: &Entry,
        shows: Shows,
        hovered: bool,
    ) {
        let theme = &paint.on.book.theme.nodes;
        let [x, y] = entry.at.map(|side| side * 30 + 2);
        let tint = match shows {
            Shows::Locked => color(1.0, 0.2, 0.2, 0.2),
            _ if hovered => color(1.0, 0.8, 0.8, 0.8),
            _ => WHITE,
        };
        let name = self.name_box(room, entry, shows);
        if let Some(name) = &name {
            let mine = &entry.name_style.background;
            let background = [mine, &theme.name_background].into_iter().find(|sprite| !sprite.is_empty()).cloned();
            let background = background.unwrap_or_else(|| {
                let path = "modonomicon/themes/default/node/entry_backgrounds/name_background";
                Sprite::new(crate::ids::own(path), 200, 26)
            });
            let tint = multiply(multiply(theme.name_tint, entry.name_style.background_color), tint);
            canvas.sprite_named(&background.id, name.rect, tint);
        }
        canvas.sprite_named(&entry.background.id, [x, y, 26, 26], tint);
        canvas.icon(&entry.icon, x + 5, y + 5);
        let unread = shows == Shows::Unlocked && (paint.unread)(Some(&entry.id), &entry.category);
        if unread {
            paint.on.unread(canvas, x + 18, y - 2, hovered);
        }
        if shows == Shows::Unlocked {
            paint.marker(canvas, entry, x - 4, y - 2 + if unread { 12 } else { 0 });
        }
        if let Some(name) = name {
            let color = match shows {
                Shows::Locked => 0xFFAA_AAAA,
                _ => multiply(theme.name_color, entry.name_style.text_color),
            };
            canvas.text_at(&word(&entry.name), name.text[0], name.text[1], color, true);
        }
    }

    /// `renderBackground`.
    fn background(&self, canvas: &mut Canvas<'_>, category: &Category, size: [i32; 2]) {
        let inner = Node::inner(size);
        if inner[2] <= 0 || inner[3] <= 0 {
            return;
        }
        let own = category.background_size;
        let speeds = category.parallax.iter().map(|layer| layer.speed.abs());
        let fastest = Some(speeds.fold(0.0, f32::max)).filter(|speed| *speed != 0.0).unwrap_or(1.0);
        if category.parallax.is_empty() && category.background_mode != Backdrop::Repeat {
            let (from, src, whole) =
                self.mapped(category, category.background_mode, category.background_overscan, 1.0, inner);
            canvas.picture_part(&category.background, inner, from, src, whole);
            return;
        }
        let most = own[0].max(own[1]) as f32;
        let frame = Node::frame(size);
        let scales = frame.map(|side| most * 2.0 / (most + FRAME as f32 - side as f32));
        let scale = scales[0].max(scales[1]);
        let extra = [0, 1].map(|axis| match scales[axis] == scale {
            true => 0.0,
            false => (most - (inner[axis + 2] as f32 + most * 2.0 / scale)) / 2.0,
        });
        // Width and height are the other way around in the original too.
        let whole = [own[1], own[0]].map(|side| (side as f32 * category.background_zoom) as i32);
        if category.parallax.is_empty() {
            let from = [0, 1].map(|axis| (self.scroll[axis] + most) / scale + extra[axis]);
            canvas.picture(&category.background, inner, from, [inner[2], inner[3]], whole);
        }
        for layer in &category.parallax {
            if layer.vanish_zoom != -1.0 && layer.vanish_zoom <= self.zoom {
                continue;
            }
            if layer.mode != Backdrop::Repeat {
                let share = layer.speed / fastest;
                let (from, src, whole) = self.mapped(category, layer.mode, layer.overscan, share, inner);
                canvas.picture_part(&layer.picture, inner, from, src, whole);
                continue;
            }
            let slower = scale / layer.speed;
            let from = [0, 1]
                .map(|axis| (self.scroll[axis] + category.max_scroll[axis] as f32) / slower + extra[axis]);
            canvas.picture(&layer.picture, inner, from, [inner[2], inner[3]], whole);
        }
    }

    /// `renderBackgroundMapped`, `renderNonTilingParallaxLayer`: which part of a picture fills the frame.
    fn mapped(
        &self,
        category: &Category,
        mode: Backdrop,
        overscan: f32,
        share: f32,
        inner: Rect,
    ) -> ([i32; 2], [i32; 2], [i32; 2]) {
        let own = category.background_size.map(|side| side.max(1));
        let (mut base, mut part) = ([0; 2], own);
        if mode == Backdrop::Fit {
            let cover = (inner[2] as f32 / own[0] as f32).max(inner[3] as f32 / own[1] as f32);
            part = [0, 1].map(|axis| round(inner[axis + 2] as f32 / cover).max(1).min(own[axis]));
            base = [0, 1].map(|axis| (own[axis] - part[axis]) / 2);
        }
        let overscan = overscan.max(1.0);
        let src = [0, 1].map(|axis| round(part[axis] as f32 / overscan).max(1).min(own[axis]));
        let from = [0, 1].map(|axis| {
            let most = category.max_scroll[axis];
            let moved = match overscan > 1.0 && most > 0 {
                true => (self.scroll[axis] / most as f32 * share).clamp(-1.0, 1.0),
                false => 0.0,
            };
            let free = own[axis] - src[axis];
            let middle = base[axis] as f32 + (part[axis] - src[axis]) as f32 / 2.0;
            round(middle + moved * free as f32 / 2.0).clamp(0, free)
        });
        (from, src, own)
    }
}
