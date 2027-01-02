//! The buttons of a book, `client/gui/book/button`: how they look, and how the mouse and the keyboard use them.
use super::canvas::{Canvas, Rect, WHITE, color, holds};
use super::room::{Clock, Dressed, Room, in_font, word};
use super::tip::{Place, Tip};
use crate::i18n;
use crate::looks::{ButtonArt, LOCK};
use crate::marks::Address;
use crate::model::theme::Sprite;
use crate::model::{Entry, Icon};
use crate::shelf::Eyes;
use crate::spoken::Said;
use mod_api::{CursorShape, ItemStack, Text};

/// How far a button at the side sticks under the frame.
pub const SLIDE: i32 = 16;
/// `EntryListButton.ANIM_TIME`.
const ANIMATION: f32 = 5.0;

/// What a button does.
#[derive(Clone, Debug, PartialEq)]
pub enum Press {
    /// To the page on the left, or on the right.
    Flip { left: bool },
    Back,
    Exit,
    Category(String),
    ScrollCategories(i32),
    Search,
    Bookmarks,
    Unlocked,
    ReadAll,
    /// A row in a list, with where a bookmark goes to.
    Entry(String, Option<Address>),
    CategoryRow(String),
    AddBookmark,
    RemoveBookmark,
    Tab(usize),
    CloseTab,
    /// To another picture of the page with this number on the screen.
    Picture { sheet: usize, forward: bool },
    Preview { sheet: usize, layers: bool },
}

/// How a button is drawn.
#[derive(Clone, Debug)]
pub enum Look {
    /// `BookButton`, with a text that belongs to the screen.
    Simple { art: ButtonArt, hint: Option<Text> },
    /// A button that comes from under the frame.
    Side { background: Sprite, icon: Sprite, wide: i32, nudge: i32, overlap: i32 },
    Category(String),
    CategoryRow(String),
    EntryRow(String),
    Tab { left: bool, icon: Option<Icon>, stack: Option<ItemStack> },
}

#[derive(Clone, Debug)]
pub struct Widget {
    pub press: Press,
    pub rect: Rect,
    /// What the narrator says.
    pub name: Text,
    pub tip: Option<Text>,
    pub look: Look,
    /// Whether it does something now.
    pub active: bool,
    pub hovered: bool,
    /// How long the mouse is on it already.
    warm: f32,
}

impl Widget {
    pub fn new(press: Press, rect: Rect, name: Text, look: Look) -> Widget {
        Widget { press, rect, name, tip: None, look, active: true, hovered: false, warm: 0.0 }
    }

    /// `BookButton`, whose text beside the mouse is also its name.
    pub fn simple(press: Press, rect: Rect, art: ButtonArt, name: &str, hint: &str) -> Widget {
        Widget::new(press, rect, word(name), Look::Simple { art, hint: Some(word(hint)) })
    }

    pub fn tipped(mut self, tip: Text) -> Widget {
        self.tip = Some(tip);
        self
    }

    /// `playDownSound`: rows of a list are silent.
    fn is_silent(&self) -> bool {
        matches!(self.look, Look::CategoryRow(_) | Look::EntryRow(_))
    }

    /// `renderSlidingButton`, `renderRightIcon`.
    fn side(&self, canvas: &mut Canvas<'_>, shift: i32, look: (&Sprite, &Sprite), wide: i32, nudge: i32, overlap: i32) {
        let [x, y, _, height] = self.rect;
        let (background, icon) = look;
        let further = i32::from(self.hovered);
        let left = x - SLIDE + further;
        let overlap = overlap.clamp(0, SLIDE);
        canvas.push();
        canvas.shift(shift as f32, 0.0);
        let cut = x + shift - overlap;
        canvas.clip(cut, y, cut + wide + overlap - further, y + height);
        canvas.sprite_in(background, [left, y, wide, height]);
        canvas.unclip();
        if !icon.is_empty() {
            let [width, height] = [icon.width, icon.height].map(|side| round(side as f32 * (2.0 / 3.0)).max(1));
            let at = [left + wide - 11 - width + nudge, y + 2 + ((16 - height) / 2).max(0)];
            canvas.sprite_in(icon, [at[0], at[1], width, height]);
        }
        canvas.pop();
    }

    /// How far a category's button comes out.
    fn grows(&self, selected: bool) -> i32 {
        if selected { 3 } else { i32::from(self.hovered) }
    }

    fn category(&self, canvas: &mut Canvas<'_>, id: &str, paint: &Paint<'_>) {
        let Some(category) = paint.on.book.category(id) else { return };
        let theme = &paint.on.book.theme;
        let layout = &theme.layout;
        let selected = paint.selected == Some(id);
        let grow = self.grows(selected);
        let [x, y, width, height] = self.rect;
        let own = paint.on.looks.category_button(theme);
        let sprite = category.button.as_ref().unwrap_or(&own).state(self.hovered, selected);
        let tint = if selected || self.hovered { WHITE } else { color(1.0, 0.8, 0.8, 0.8) };
        canvas.push();
        canvas.shift(layout.category_button[0] as f32, 0.0);
        let left = x - grow;
        let place = [left, y, width + grow + layout.side_button_overlap.max(0), height];
        canvas.sprite_named(&sprite.id, place, tint);
        canvas.shift((left + 8 + layout.category_icon[0]) as f32, (y + 2 + layout.category_icon[1]) as f32);
        canvas.shift(8.0, 8.0);
        canvas.scale(layout.category_icon_scale);
        canvas.shift(-8.0, -8.0);
        canvas.icon(&category.icon, 0, 0);
        if !paint.eyes.sees_category(category) {
            canvas.sprite_in(&paint.on.looks.get(LOCK), [8, 8, 8, 8]);
        }
        canvas.pop();
    }

    /// `extractUnreadIndicator`, over the frame.
    pub fn unread(&self, canvas: &mut Canvas<'_>, paint: &Paint<'_>) {
        let Look::Category(id) = &self.look else { return };
        let Some(category) = paint.on.book.category(id) else { return };
        if !(paint.unread)(None, id) || !paint.eyes.sees_category(category) {
            return;
        }
        let grow = self.grows(paint.selected == Some(id));
        let [x, y, width, _] = self.rect;
        let left = x + paint.on.book.theme.layout.category_button[0];
        paint.on.unread(canvas, left - grow + width + grow - 11 + 2, y - 2, self.hovered);
    }

    /// `CategoryListButton` and `EntryListButton`.
    fn row(&mut self, canvas: &mut Canvas<'_>, what: Row<'_>, paint: &Paint<'_>) {
        let clock = paint.clock;
        let way = if self.hovered { 1.0 } else { -1.0 };
        self.warm = (self.warm + way * clock.delta).clamp(0.0, ANIMATION);
        let share = (self.warm + way * paint.elapsed).clamp(0.0, ANIMATION) / ANIMATION;
        let [x, y, width, height] = self.rect;
        let (icon, name, sees) = match what {
            Row::Category(category) => (&category.icon, &category.name, paint.eyes.sees_category(category)),
            Row::Entry(entry) => (&entry.icon, &entry.name, paint.eyes.sees_entry(entry)),
        };
        canvas.push();
        canvas.scale(0.5);
        let to = x + (width as f32 * share) as i32;
        canvas.fill(x * 2, (y - 1) * 2, to * 2, (y + height + 1) * 2, 0x2200_0000);
        match sees {
            true => canvas.icon(icon, x * 2 + 2, y * 2 + 2),
            false => paint.on.lock(canvas, x * 2 + 2, y * 2 + 2, color(0.7, 1.0, 1.0, 1.0)),
        }
        canvas.pop();
        let name = in_font(word(if sees { name } else { i18n::SEARCH_ENTRY_LOCKED }), paint.font);
        let (at_x, at_y) = (x + 12, y + 1);
        canvas.push();
        let scale = (112.0 / canvas.width(&name) as f32).min(1.0);
        if scale < 1.0 {
            let [left, top] = [at_x as f32, at_y as f32];
            canvas.shift(left - left * scale, top - top * scale + (9.0 - 9.0 * scale) / 2.0);
            canvas.scale(scale);
        }
        canvas.text(&name, at_x, at_y, 0xFF00_0000, false);
        canvas.pop();
        if !sees {
            return;
        }
        match what {
            Row::Category(category) if (paint.unread)(None, &category.id) => {
                canvas.push();
                canvas.scale(0.5);
                paint.on.unread(canvas, x * 2 + 124 * 2 - 11 - 2, y * 2 + 2, self.hovered);
                canvas.pop();
            }
            Row::Entry(entry) => paint.marker(canvas, entry, x - 4, y - 2),
            _ => {}
        }
    }

    /// `EntryTabButton`.
    fn tab(&self, canvas: &mut Canvas<'_>, left: bool, shown: (&Option<Icon>, &Option<ItemStack>), paint: &Paint<'_>) {
        use crate::looks::{TAB_LEFT, TAB_LEFT_ACTIVE, TAB_RIGHT, TAB_RIGHT_ACTIVE};
        let open = matches!(self.press, Press::Tab(tab) if paint.open_tab == Some(tab));
        let art = match (left, open) {
            (true, false) => TAB_LEFT,
            (true, true) => TAB_LEFT_ACTIVE,
            (false, false) => TAB_RIGHT,
            (false, true) => TAB_RIGHT_ACTIVE,
        };
        let background = paint.on.looks.get(art);
        let shift = paint.on.book.theme.layout.search_button[0];
        let further = i32::from(self.hovered);
        let [x, y, width, height] = self.rect;
        let wide = width + SLIDE;
        let icon_x = if left {
            canvas.push();
            canvas.shift(-shift as f32, 0.0);
            canvas.clip(x - SLIDE - shift + further, y, x + width - shift, y + height);
            canvas.sprite_in(&background, [x - further, y, wide, height]);
            canvas.unclip();
            canvas.pop();
            x - further + 15 - shift
        } else {
            self.side(canvas, shift, (&background, &Sprite::empty()), wide, 0, 0);
            x - SLIDE + further + wide - 15 - 11 + shift
        };
        canvas.push();
        canvas.shift(icon_x as f32, (y + 4) as f32);
        canvas.scale(2.0 / 3.0);
        match shown {
            (Some(icon), _) => canvas.icon(icon, 0, 0),
            (None, Some(stack)) => canvas.item(stack, 0, 0),
            _ => {}
        }
        canvas.pop();
    }
}

enum Row<'a> {
    Category(&'a crate::model::Category),
    Entry(&'a Entry),
}

/// What buttons ask when they are drawn.
pub struct Paint<'a> {
    pub on: &'a Dressed,
    pub eyes: &'a Eyes<'a>,
    /// Whether an entry of a category, or the category itself, was never opened.
    pub unread: &'a dyn Fn(Option<&str>, &str) -> bool,
    pub clock: Clock,
    /// How many ticks this picture takes, as Java gives it to a screen.
    pub elapsed: f32,
    pub font: &'a str,
    pub selected: Option<&'a str>,
    pub open_tab: Option<usize>,
    /// Whether the keyboard was used last.
    pub keyboard: bool,
}

impl Paint<'_> {
    /// `shouldShowMarker` and `drawMarkerIndicator`, of an entry that isn't locked.
    pub fn marker(&self, canvas: &mut Canvas<'_>, entry: &Entry, x: i32, y: i32) {
        if entry.marker_condition.is_none() || self.eyes.sees(&entry.marker_condition) {
            return;
        }
        let sprite = self.on.looks.marker(&self.on.book.theme, entry);
        if !sprite.is_empty() {
            canvas.sprite(&sprite, x, y);
        }
    }
}

/// `Math.round`.
pub fn round(number: f32) -> i32 {
    (number + 0.5).floor() as i32
}

/// An arrow key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Up,
    Down,
    Left,
    Right,
}

impl Way {
    pub fn of(key: &str) -> Option<Way> {
        Some(match key {
            "key.keyboard.up" => Way::Up,
            "key.keyboard.down" => Way::Down,
            "key.keyboard.left" => Way::Left,
            "key.keyboard.right" => Way::Right,
            _ => return None,
        })
    }

    /// Where something begins and ends in this direction, so that further is always more.
    fn along(self, [x, y, width, height]: Rect) -> [i64; 2] {
        let [from, to] = match self {
            Way::Right => [x, x + width - 1],
            Way::Left => [1 - x - width, -x],
            Way::Down => [y, y + height - 1],
            Way::Up => [1 - y - height, -y],
        };
        [from.into(), to.into()]
    }

    fn across(self, [x, y, width, height]: Rect) -> [i64; 2] {
        match self {
            Way::Left | Way::Right => Way::Down.along([x, y, width, height]),
            Way::Up | Way::Down => Way::Right.along([x, y, width, height]),
        }
    }

    /// The side of something that lies in this direction, as thin as it can be.
    fn border(self, [x, y, width, height]: Rect) -> Rect {
        match self {
            Way::Right => [x + width - 1, y, 1, height],
            Way::Left => [x, y, 1, height],
            Way::Down => [x, y + height - 1, width, 1],
            Way::Up => [x, y, width, 1],
        }
    }

    fn back(self) -> Way {
        match self {
            Way::Up => Way::Down,
            Way::Down => Way::Up,
            Way::Left => Way::Right,
            Way::Right => Way::Left,
        }
    }

    /// `nextFocusPathInDirection`: what is straight ahead, the nearest first, then anything on that side.
    pub fn next(self, from: Option<Rect>, screen: [i32; 2], others: &[(usize, Rect)]) -> Vec<usize> {
        let from = match from {
            Some(rect) => self.border(rect),
            None => self.back().border([0, 0, screen[0], screen[1]]),
        };
        let ([start, end], [low, high]) = (self.along(from), self.across(from));
        let mut ahead: Vec<_> = others.iter().map(|&(at, rect)| (at, self.along(rect), self.across(rect))).collect();
        ahead.retain(|(_, [near, far], side)| {
            low.max(side[0]) <= high.min(side[1]) && (*near > start || *near == start && *far > end)
        });
        ahead.sort_by_key(|(_, [near, _], side)| (*near, side[0]));
        let mut around: Vec<_> = others.iter().map(|&(at, rect)| (at, self.along(rect)[0], self.across(rect))).collect();
        around.retain(|(_, near, _)| *near > end);
        around.sort_by_key(|(_, near, side)| {
            let (far, aside) = (near - end, (side[0] + side[1]) / 2 - (low + high) / 2);
            far * far + aside * aside
        });
        ahead.iter().map(|found| found.0).chain(around.iter().map(|found| found.0)).collect()
    }
}

/// What a click on the buttons did.
#[derive(Clone, Debug, PartialEq)]
pub enum Clicked {
    /// No button there.
    Nothing,
    /// A button that doesn't do anything with it.
    Swallowed,
    Pressed(Press),
}

/// The buttons of one screen, `Screen.children`.
#[derive(Default)]
pub struct Widgets {
    pub all: Vec<Widget>,
    pub focus: Option<usize>,
    /// The screen just opened: nothing chose a button yet.
    fresh: bool,
}

impl Widgets {
    /// `rebuildWidgets`.
    pub fn clear(&mut self) {
        self.all.clear();
        self.focus = None;
        self.fresh = true;
    }

    pub fn add(&mut self, widget: Widget) {
        self.all.push(widget);
    }

    /// Takes buttons away, and keeps the others.
    pub fn remove(&mut self, gone: impl Fn(&Widget) -> bool) {
        let focused = self.focus.take().map(|at| self.all[at].press.clone());
        self.all.retain(|widget| !gone(widget));
        self.focus = focused.and_then(|press| self.all.iter().position(|widget| widget.press == press));
    }

    /// `isMouseOverWidget`.
    pub fn at(&self, mouse: [f32; 2]) -> Option<&Widget> {
        self.all.iter().find(|widget| widget.active && holds(widget.rect, mouse))
    }

    /// `ContainerEventHandler.mouseClicked`.
    pub fn click(&mut self, room: &Room<'_>, mouse: [f32; 2], button: i32) -> Clicked {
        let Some(at) = self.all.iter().position(|widget| widget.active && holds(widget.rect, mouse)) else {
            return Clicked::Nothing;
        };
        if button != 0 {
            return Clicked::Swallowed;
        }
        self.focus = Some(at);
        self.press(room, at)
    }

    fn press(&self, room: &Room<'_>, at: usize) -> Clicked {
        let widget = &self.all[at];
        if !widget.is_silent() {
            room.host.play_local_sound(&mod_api::SoundPlay::ui("minecraft:ui.button.click").with_volume(0.25), 0);
        }
        Clicked::Pressed(widget.press.clone())
    }

    /// Enter or space.
    pub fn enter(&self, room: &Room<'_>) -> Clicked {
        match self.focus {
            Some(at) if self.all[at].active => self.press(room, at),
            _ => Clicked::Nothing,
        }
    }

    pub fn tab(&mut self, back: bool) {
        let count = self.all.len();
        // Once around, and back to itself.
        let mut next = (0..count).map(|by| match (self.focus, back) {
            (Some(at), false) => (at + 1 + by) % count,
            (Some(at), true) => (at + 2 * count - 1 - by) % count,
            (None, false) => by,
            (None, true) => count - 1 - by,
        });
        if let Some(at) = next.find(|at| self.all[*at].active) {
            self.focus = Some(at);
        }
    }

    pub fn arrow(&mut self, way: Way, screen: [i32; 2]) {
        let from = self.focus.map(|at| self.all[at].rect);
        let others = self.all.iter().enumerate().filter(|(at, _)| Some(*at) != self.focus);
        let others: Vec<_> = others.map(|(at, widget)| (at, widget.rect)).collect();
        let found = way.next(from, screen, &others).into_iter().find(|at| self.all[*at].active);
        self.focus = found.or(self.focus);
    }

    /// `setInitialFocus`: after a key, the first button is chosen already.
    fn first(&mut self, keyboard: bool) {
        if std::mem::take(&mut self.fresh) && keyboard {
            self.tab(false);
        }
    }

    /// For the narrator, who passes over what can't be used.
    pub fn said(&self, plain: &dyn Fn(&Text) -> String) -> Vec<Said> {
        let usable = self.all.iter().enumerate().filter(|(_, widget)| widget.active);
        let said = usable.map(|(at, widget)| Said {
            name: plain(&widget.name),
            hint: widget.tip.as_ref().map(plain),
            rect: widget.rect,
            order: at as i32,
            hovered: widget.hovered,
            focused: self.focus == Some(at),
        });
        said.collect()
    }

    /// Draws those that `which` says, in their order.
    pub fn draw(&mut self, canvas: &mut Canvas<'_>, mouse: [i32; 2], paint: &Paint<'_>, which: impl Fn(&Widget) -> bool) {
        self.first(paint.keyboard);
        for at in 0..self.all.len() {
            let focused = self.focus == Some(at);
            let widget = &mut self.all[at];
            if !which(widget) {
                continue;
            }
            widget.hovered = holds(widget.rect, mouse.map(|side| side as f32));
            widget.draw(canvas, mouse, paint);
            if widget.hovered {
                canvas.draw.request_cursor(match widget.active {
                    true => CursorShape::PointingHand,
                    false => CursorShape::NotAllowed,
                });
            }
            let keyboard = focused && paint.keyboard;
            if let Some(tip) = widget.tip.as_ref().filter(|_| widget.hovered || keyboard) {
                let place = match widget.hovered {
                    true => Place::Button { rect: widget.rect, mouse },
                    false => Place::Under(widget.rect),
                };
                let tip = Tip::of_button(canvas.host, tip, place).over_others(focused);
                canvas.tooltip(tip);
            }
        }
    }
}

impl Widget {
    fn draw(&mut self, canvas: &mut Canvas<'_>, mouse: [i32; 2], paint: &Paint<'_>) {
        match self.look.clone() {
            Look::Simple { art, hint } => {
                if !self.active {
                    return;
                }
                canvas.sprite(&paint.on.looks.button(art, self.hovered), self.rect[0], self.rect[1]);
                if let Some(hint) = hint.filter(|_| self.hovered) {
                    canvas.hint(Tip::new(vec![hint], mouse));
                }
            }
            Look::Side { background, icon, wide, nudge, overlap } => {
                let shift = paint.on.book.theme.layout.search_button[0];
                self.side(canvas, shift, (&background, &icon), wide, nudge, overlap);
            }
            Look::Category(id) => self.category(canvas, &id, paint),
            Look::CategoryRow(id) => {
                if let Some(category) = paint.on.book.category(&id) {
                    self.row(canvas, Row::Category(category), paint);
                }
            }
            Look::EntryRow(id) => {
                if let Some(entry) = paint.on.book.entry(&id) {
                    self.row(canvas, Row::Entry(entry), paint);
                }
            }
            Look::Tab { left, icon, stack } => self.tab(canvas, left, (&icon, &stack), paint),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::looks::EXIT;

    fn four() -> Widgets {
        let mut all = Widgets::default();
        for (at, active) in [([0, 0], true), ([0, 30], false), ([50, 0], true), ([50, 30], true)] {
            let mut one = Widget::simple(Press::Exit, [at[0], at[1], 10, 10], EXIT, "a", "a");
            one.active = active;
            all.add(one);
        }
        all
    }

    #[test]
    fn the_keyboard_goes_from_button_to_button() {
        let mut all = four();
        let mut seen = Vec::new();
        for _ in 0..4 {
            all.tab(false);
            seen.push(all.focus.unwrap());
        }
        assert_eq!(seen, [0, 2, 3, 0]);
        all.tab(true);
        assert_eq!(all.focus, Some(3));
        all.focus = None;
        all.tab(true);
        assert_eq!(all.focus, Some(3));
        all.arrow(Way::Up, [100, 100]);
        assert_eq!(all.focus, Some(2));
        all.arrow(Way::Left, [100, 100]);
        assert_eq!(all.focus, Some(0));
        // What is below can't be used, so it goes to what is there on that side.
        all.arrow(Way::Down, [100, 100]);
        assert_eq!(all.focus, Some(3));
        Widgets::default().tab(false);
    }

    #[test]
    fn a_screen_opened_with_a_key_starts_at_its_first_button() {
        for (keyboard, focus) in [(true, Some(0)), (false, None)] {
            let mut all = four();
            all.fresh = true;
            all.first(keyboard);
            assert_eq!(all.focus, focus);
            // Only when it opens.
            all.focus = None;
            all.first(true);
            assert_eq!(all.focus, None);
        }
    }

    #[test]
    fn the_narrator_hears_of_the_buttons_that_work() {
        let mut all = four();
        all.focus = Some(2);
        all.all[3].tip = Some(Text::literal("tip"));
        let said = all.said(&|text| text.plain());
        let told: Vec<_> = said.iter().map(|one| (one.order, one.focused, one.hint.as_deref())).collect();
        assert_eq!(told, [(0, false, None), (2, true, None), (3, false, Some("tip"))]);
    }
}
