//! Opens and closes the books, and remembers where the player was: `BookGuiManager`.
use super::assoc::Assoc;
use super::canvas::{Canvas, Pictures};
use super::entry::Open;
use super::index::{Index, What, say};
use super::mine::Base;
use super::node::{Map, Node};
use super::preview::Preview;
use super::room::{Dressed, Go, Room, word};
use super::{clipboard, settings, toast};
use super::widget::{Way, Widgets};
use crate::i18n;
use crate::ids::ID;
use crate::item::BOOK_ID;
use crate::log;
use crate::looks::{self, Looks};
use crate::marks::{Address, EntryMark};
use crate::model::problem::Problem;
use crate::model::{Book, Category, Display, EntryKind};
use crate::network::{Act, Pair};
use crate::spoken::{self, Spoken};
use crate::viewer;
use mod_api::text::TextClick;
use mod_api::{ClientHost, DrawContext, EquipmentSlot, Identifier, PackType, Text};
use std::collections::HashMap;
use std::sync::Arc;

/// Where the mouse is for a screen that isn't the one on top.
const AWAY: [i32; 2] = [1 << 20; 2];
/// So many links to other places can follow each other when a book opens. A circle of them makes the original crash.
const MOST_LINKS: u32 = 100;

enum Parent {
    Node(Node),
    Index(Index),
}

/// The open category. In the frame of a book its entries are in `Node::map`.
struct Shelved {
    id: String,
    list: Option<Index>,
}

struct Stack {
    on: Dressed,
    parent: Parent,
    category: Option<Shelved>,
    entry: Option<Open>,
    /// What was looked for, bookmarks and the like, over everything else.
    lists: Vec<Index>,
    /// The game asked about a link, or JEI showed a recipe. The original comes back from that with only the screen that had the link: the rest of
    /// the book and the dark behind it are gone, and its cross closes everything.
    alone: bool,
}

/// `BookErrorScreen`.
struct Broken {
    on: Option<Dressed>,
    text: Text,
}

/// What the mouse or the keyboard did.
#[derive(Clone, Copy, Debug)]
pub enum Input<'a> {
    Click { mouse: [f32; 2], button: i32 },
    Drag { button: i32, by: [f32; 2] },
    Wheel { mouse: [f32; 2], by: f64 },
    Key { key: &'a str, shift: bool, control: bool },
    Letter(char),
}

#[derive(Default)]
pub struct Desk {
    pub base: Base,
    pub preview: Preview,
    pub assoc: Assoc,
    stack: Option<Stack>,
    broken: Option<Broken>,
    looks: HashMap<String, Arc<Looks>>,
    pub pictures: Pictures,
    /// The game shows our screen, as far as we know.
    showing: bool,
    size: [i32; 2],
    links: u32,
    /// The server waits until the game's files are read again.
    pub reloads: bool,
    /// Another mod shows a window of its own over the book.
    covered: bool,
    /// The arrows turn pages in a list or an entry, and then no button shows its tooltip because of the keyboard.
    quiet: bool,
}

/// The window as the game measures it for screens.
fn size(host: &dyn ClientHost) -> [i32; 2] {
    let scale = host.gui_scale().unwrap_or(1).max(1);
    host.window_size().unwrap_or_default().map(|side| side.div_ceil(scale) as i32)
}

pub fn is_ours(host: &dyn ClientHost) -> bool {
    host.mod_screen() == Some(ID)
}

impl Stack {
    fn build(&mut self, room: &Room<'_>) {
        self.build_parent(room);
        if let Some(list) = self.category.as_mut().and_then(|category| category.list.as_mut()) {
            list.build(room);
        }
        if let Some(entry) = &mut self.entry {
            entry.build(room);
        }
        self.lists.iter_mut().for_each(|list| list.build(room));
    }

    fn build_parent(&mut self, room: &Room<'_>) {
        match &mut self.parent {
            Parent::Node(node) => node.build(room),
            Parent::Index(list) => list.build(room),
        }
    }

    /// The buttons of the screen on top, and its title. Only a list has one.
    fn top(&self) -> (&Widgets, Option<Text>) {
        let list = self.category.as_ref().and_then(|category| category.list.as_ref());
        match (self.lists.last(), &self.entry, list, &self.parent) {
            (Some(list), ..) | (None, None, Some(list), _) | (None, None, None, Parent::Index(list)) => {
                (&list.widgets, Some(list.title()))
            }
            (None, Some(entry), ..) => (&entry.widgets, None),
            (None, None, None, Parent::Node(node)) => (&node.widgets, None),
        }
    }

    /// Whether what is on top is the book itself, not something that opened over it.
    fn is_bare(&self) -> bool {
        let has_list = self.category.as_ref().is_some_and(|category| category.list.is_some());
        self.lists.is_empty() && self.entry.is_none() && !has_list
    }

    /// `BookPaginatedScreen`: everything but the frame of a book.
    fn has_pages(&self) -> bool {
        !self.is_bare() || matches!(self.parent, Parent::Index(_))
    }

    /// Only the screen on top hears of it.
    fn take(&mut self, room: &mut Room<'_>, input: Input<'_>) {
        let node = match &mut self.parent {
            Parent::Node(node) => Some(node),
            Parent::Index(_) => None,
        };
        if let Some(list) = self.lists.last_mut() {
            return give(list, room, None, input);
        }
        if let Some(entry) = &mut self.entry {
            return match input {
                Input::Click { mouse, button } => entry.click(room, mouse, button),
                Input::Wheel { by, .. } => entry.wheel(room, by),
                Input::Key { key, shift, .. } => entry.key(room, key, shift),
                Input::Drag { .. } | Input::Letter(_) => {}
            };
        }
        if let Some(list) = self.category.as_mut().and_then(|category| category.list.as_mut()) {
            return give(list, room, node, input);
        }
        match (&mut self.parent, input) {
            (Parent::Index(list), input) => give(list, room, None, input),
            (Parent::Node(node), Input::Click { mouse, button }) => node.click(room, mouse, button),
            (Parent::Node(node), Input::Drag { button, by }) => node.drag(button, by),
            (Parent::Node(node), Input::Wheel { mouse, by }) => node.wheel(room, mouse, by),
            (Parent::Node(node), Input::Key { key, shift, .. }) => node.key(room, key, shift),
            (Parent::Node(_), Input::Letter(_)) => {}
        }
    }

    fn draw(&mut self, canvas: &mut Canvas<'_>, room: &Room<'_>, mouse: [i32; 2], keyboard: bool) {
        let has_list = self.category.as_ref().is_some_and(|category| category.list.is_some());
        let (has_entry, has_more) = (self.entry.is_some(), !self.lists.is_empty());
        let on_top = |covered: bool| if covered { AWAY } else { mouse };
        match &mut self.parent {
            _ if self.alone && (has_list || has_entry) => {}
            // A list of entries over it hands it the mouse.
            Parent::Node(node) => node.draw(canvas, room, on_top(has_entry || has_more), keyboard),
            Parent::Index(list) if !has_list => list.draw(canvas, room, on_top(has_entry || has_more), keyboard),
            Parent::Index(_) => {}
        }
        canvas.done();
        if let Some(list) = self.category.as_mut().and_then(|category| category.list.as_mut())
            && !has_entry
        {
            list.draw(canvas, room, on_top(has_more), keyboard);
            canvas.done();
        }
        if let Some(entry) = &mut self.entry {
            entry.draw(canvas, room, on_top(has_more), keyboard);
            canvas.done();
        }
        let last = self.lists.len();
        for (number, list) in self.lists.iter_mut().enumerate() {
            list.draw(canvas, room, on_top(number + 1 < last), keyboard);
            canvas.done();
        }
    }
}

/// `setLastInputType(NONE)`, until the player uses something else that counts.
fn is_quiet(quiet: bool, has_pages: bool, input: Input<'_>) -> bool {
    match input {
        Input::Key { key, .. } if Way::of(key).is_some() => has_pages,
        Input::Key { key: "key.keyboard.tab", .. } | Input::Click { .. } => false,
        _ => quiet,
    }
}

fn give(list: &mut Index, room: &mut Room<'_>, node: Option<&mut Node>, input: Input<'_>) {
    match input {
        Input::Click { mouse, button } => list.click(room, node, mouse, button),
        Input::Wheel { mouse, by } => list.wheel(room, node, mouse, by),
        Input::Key { key, shift, control } => list.key(room, key, shift, control),
        Input::Letter(letter) => list.typed(room, letter),
        Input::Drag { .. } => {}
    }
}

impl Desk {
    pub fn is_open(&self) -> bool {
        self.stack.is_some() || self.broken.is_some()
    }

    /// JEI's window opened over the book, or closed.
    pub fn cover(&mut self, host: &dyn ClientHost, covered: bool) {
        self.covered = covered;
        let Desk { base, stack: Some(stack), .. } = self else { return };
        if covered {
            stack.alone = true;
        } else {
            // `init`: the recipes on its pages begin again.
            base.with(host, |room| stack.entry.iter_mut().for_each(|entry| entry.again(room)));
        }
    }

    /// The game's files changed: other pictures may be there.
    pub fn new_files(&mut self) {
        self.looks.clear();
        self.pictures.forget();
    }

    /// The player left the world.
    pub fn leave(&mut self) {
        (self.stack, self.broken) = (None, None);
        self.preview.clear();
        self.assoc = Assoc::default();
        self.base.leave();
    }

    fn dress(&mut self, host: &dyn ClientHost, book: &Arc<Book>) -> Dressed {
        let looks = self.looks.entry(book.id.clone()).or_insert_with(|| {
            let exists = |file: &str| {
                let file = Identifier::parse(file).ok();
                file.is_some_and(|file| host.resource(PackType::ClientResources, &file).is_some())
            };
            Arc::new(Looks::new(&book.theme, exists))
        });
        Dressed { book: book.clone(), looks: looks.clone() }
    }

    // What happens every frame.

    /// Before a frame: does what the player asked for.
    pub fn frame(&mut self, host: &mut dyn ClientHost, partial: f32) {
        self.base.new_frame(partial);
        if self.showing && !is_ours(host) && !asks_about_link(host) {
            // Something else came in its place.
            (self.stack, self.broken, self.showing) = (None, None, false);
        }
        let size = size(host);
        if let Some(stack) = self.stack.as_mut().filter(|_| self.showing && asks_about_link(host)) {
            stack.alone = true;
        }
        if self.size != size {
            self.size = size;
            self.base.size = size;
            if let Desk { base, stack: Some(stack), .. } = self {
                base.with(host, |room| stack.build(room));
            }
        }
        // What a click asks for can ask for more.
        while !self.base.goes.is_empty() {
            for go in std::mem::take(&mut self.base.goes) {
                self.go(host, go);
            }
        }
        self.show(host);
        spoken::set_pauses(self.is_open() && self.pauses());
    }

    fn show(&mut self, host: &mut dyn ClientHost) {
        if self.is_open() == self.showing {
            return;
        }
        if self.showing {
            self.showing = false;
            host.mod_screen_close(ID);
            return;
        }
        // Whatever was open goes away, as for every other screen.
        if host.current_screen().is_some() && !is_ours(host) {
            host.close_screen();
        }
        self.showing = host.mod_screen_open(ID);
        if !self.showing {
            log::warn("The game didn't let a book open.");
            (self.stack, self.broken) = (None, None);
        }
    }

    /// Twenty times a second.
    pub fn tick(&mut self, host: &mut dyn ClientHost) {
        self.base.settings = settings::now();
        let news = self.base.tick(host);
        self.preview.tick(host);
        let go = self.assoc.tick(host, &self.base);
        self.base.goes.extend(go);
        let covered = self.covered;
        let Desk { base, stack: Some(stack), .. } = self else { return };
        base.with(host, |room| {
            if news.books {
                stack.entry.iter_mut().for_each(|entry| entry.again(room));
            }
            if news.research {
                stack.entry.iter_mut().for_each(|entry| entry.researched(room));
                stack.build_parent(room);
            }
            if news.marks {
                stack.entry.iter_mut().for_each(|entry| entry.marked(room));
            }
            if stack.lists.is_empty() && !covered {
                stack.entry.iter_mut().for_each(|entry| entry.tick(room));
            }
        });
    }

    pub fn take(&mut self, host: &dyn ClientHost, input: Input<'_>) {
        if self.broken.is_some() {
            if let Input::Key { key, .. } = input
                && self.base.with(host, |room| key == "key.keyboard.escape" || room.is_inventory_key(key))
            {
                self.base.goes.push(Go::CloseAll);
            }
            return;
        }
        let Desk { base, stack: Some(stack), quiet, .. } = self else { return };
        *quiet = is_quiet(*quiet, stack.has_pages(), input);
        base.with(host, |room| stack.take(room, input));
    }

    pub fn draw(&mut self, host: &dyn ClientHost, draw: &mut dyn DrawContext, mouse: [f32; 2], keyboard: bool) {
        if asks_about_link(host) {
            // The game makes it darker itself.
            draw.blur_behind();
            return;
        }
        if !self.stack.as_ref().is_some_and(|stack| stack.alone) {
            let [width, height] = draw.size();
            draw.blur_behind();
            draw.draw_menu_background([0.0, 0.0, width, height], host.local_player().is_some());
        }
        let mouse = mouse.map(|side| side.floor() as i32);
        let keyboard = keyboard && !self.quiet;
        let Desk { base, stack, broken, pictures, .. } = self;
        let mut canvas = Canvas::new(host, draw, pictures);
        if let Some(broken) = broken {
            broken.draw(&mut canvas);
            canvas.done();
        } else if let Some(stack) = stack {
            base.with(host, |room| stack.draw(&mut canvas, room, mouse, keyboard));
        }
        let plain = |text: &Text| host.text_string(text).unwrap_or_default();
        spoken::say(|| match &self.stack {
            Some(stack) => {
                let (widgets, title) = stack.top();
                Spoken { title: title.as_ref().map(plain).unwrap_or_default(), buttons: widgets.said(&plain) }
            }
            None => Spoken::default(),
        });
    }

    /// `isPauseScreen` of the screen on top.
    fn pauses(&self) -> bool {
        let Some(stack) = self.stack.as_ref().filter(|_| !self.covered) else { return false };
        match stack.lists.last() {
            Some(list) => list.pauses(),
            None => stack.is_bare() && self.base.settings.pause_game_when_open,
        }
    }

    // `BookGuiManager`.

    fn go(&mut self, host: &mut dyn ClientHost, go: Go) {
        self.links = 0;
        match go {
            Go::Tell(act) => self.base.tell(host, &act),
            Go::Book(address) => self.open_book(host, address),
            Go::Category(id, address) => self.open_category(host, &id, &address),
            Go::Entry(id, address) => self.open_entry(host, &id, &address),
            Go::Jump(address) => self.jump(host, &address),
            Go::JumpToTab(address, tab) => {
                self.jump(host, &address);
                let Desk { base, stack: Some(Stack { entry: Some(open), .. }), .. } = self else { return };
                if address.entry.as_ref() == Some(&open.entry.id) {
                    base.with(host, |room| open.show_tab(room, tab));
                }
            }
            Go::Show(list) => {
                let Desk { base, stack: Some(stack), .. } = self else { return };
                let mut list = Index::list(stack.on.clone(), list);
                base.with(host, |room| list.build(room));
                stack.lists.push(list);
            }
            Go::Pop => {
                if let Some(stack) = &mut self.stack {
                    stack.lists.pop();
                }
            }
            Go::Remember(place) => self.base.remember(place),
            Go::Back => {
                let book = self.stack.as_ref().map(|stack| stack.on.id().to_owned());
                if let Some(place) = book.and_then(|book| self.base.history.get_mut(&book)?.pop()) {
                    self.jump(host, &place);
                }
            }
            Go::CloseEntry => {
                self.close_entry(host, false);
                self.close_alone(host);
            }
            Go::CloseCategory => {
                self.close_category(host);
                self.close_alone(host);
            }
            Go::LeaveEntry => self.leave_entry(host),
            Go::LeaveCategory => self.leave_category(host),
            Go::LeaveBook => self.close_book(host),
            Go::CloseAll => self.close_all(host),
            Go::Click(click) => clicked(host, &click),
            Go::Preview { multiblock, name, layers } => {
                if let Some(what) = self.base.shelf.multiblocks.get(&multiblock) {
                    self.preview.set(what.clone(), name, layers);
                }
            }
            Go::Lookup { stack, uses } => {
                if !viewer::show(host, &stack, uses) && viewer::is_there() {
                    toast::nothing_found(host);
                }
            }
        }
    }

    /// `showErrorScreen`.
    fn is_broken(&mut self, host: &dyn ClientHost, id: &str) -> bool {
        let shelf = self.base.shelf.clone();
        let book = shelf.book(id);
        if book.is_none() {
            log::warn(&format!("Cannot open book '{id}': the book is unknown or failed to load."));
        }
        if book.is_some() && !shelf.is_broken(id) {
            return false;
        }
        let text = match book {
            None => Text::translate(i18n::BOOK_NOT_FOUND.to_owned(), vec![Text::literal(id.to_owned())]),
            Some(_) => self.what_is_wrong(host, id),
        };
        let on = book.map(|book| self.dress(host, book));
        (self.stack, self.broken) = (None, Some(Broken { on, text }));
        true
    }

    /// `prepareError`.
    fn what_is_wrong(&self, host: &dyn ClientHost, id: &str) -> Text {
        let shelf = &self.base.shelf;
        let all = shelf.problems(id);
        let failed = shelf.has_failed(id);
        let is_first = |problem: &&Problem| problem.blocks && (!failed || problem.message.starts_with("Failed to build book"));
        let Some(first) = all.iter().find(is_first).or(all.first()) else {
            log::warn(&format!("No errors found for book {id}, but error screen was opened!"));
            return word(i18n::NO_ERRORS_FOUND);
        };
        let mut text = first.describe();
        if failed {
            text = format!("{}\n\n{text}", say(host, &word(i18n::BOOK_BUILD_FAILED)));
        }
        if all.len() > 1 {
            text += &format!("\n\n({} more errors, see log)", all.len() - 1);
        }
        Text::literal(text)
    }

    pub fn open_book(&mut self, host: &mut dyn ClientHost, mut address: Address) {
        self.base.make_now(host);
        if self.is_broken(host, &address.book) {
            return;
        }
        let shelf = self.base.shelf.clone();
        let Some(book) = shelf.book(&address.book) else { return };
        if let Some(entry) = book.leaflet_entry.as_ref().and_then(|entry| book.entry(entry)) {
            // `getLeafletAddress`.
            let page = address.page.max(-1);
            address = Address::exactly(&book.id, Some(&entry.category), Some(&entry.id), page);
        }
        let on = self.dress(host, book);
        let mark = self.base.marks.books.get(&book.id);
        let (open_page, saved) = mark.map_or((0, None), |mark| (mark.open_page, mark.open_category.clone()));
        let parent = match book.display() {
            Display::Node => Parent::Node(Node::new(on.clone())),
            Display::Index => Parent::Index(Index::new(on.clone(), What::Book, open_page)),
        };
        // A category that is still open is closed when the next one opens.
        let category = self.stack.take().and_then(|stack| stack.category);
        let mut stack = Stack { on, parent, category, entry: None, lists: Vec::new(), alone: false };
        self.base.with(host, |room| stack.build_parent(room));
        (self.stack, self.broken) = (Some(stack), None);
        // `getSavedOrAddressedCategory`.
        let wanted = match &address.category {
            Some(id) => Some(id.clone()),
            None if address.ignore_saved_category => None,
            None => saved,
        };
        let wanted = wanted.filter(|id| book.category(id).is_some());
        let wanted = match book.display() {
            Display::Index => wanted,
            Display::Node => wanted.or_else(|| self.first_category(host, book)),
        };
        if let Some(id) = wanted {
            self.open_category(host, &id, &address);
        } else if let Some(Stack { category, .. }) = &mut self.stack {
            *category = None;
        }
    }

    /// `getSavedOrAddressedCategoryOrDefault`, when nothing was saved or asked for.
    fn first_category(&mut self, host: &dyn ClientHost, book: &Book) -> Option<String> {
        let all = book.categories_sorted();
        if let [only] = all[..] {
            return Some(only.id.clone());
        }
        self.base.with(host, |room| {
            let eyes = room.eyes(book);
            let with_button = || all.iter().filter(|category| category.show_button);
            let is_shown = |category: &&&Category| {
                eyes.sees_category(category) || book.locked_display(category) == crate::model::Locked::ShowAsLocked
            };
            let open = with_button().find(|category| eyes.sees_category(category));
            let first = open.or_else(|| with_button().find(is_shown)).or_else(|| with_button().next());
            first.map(|category| category.id.clone())
        })
    }

    fn open_category(&mut self, host: &mut dyn ClientHost, id: &str, address: &Address) {
        let Some(on) = self.stack.as_ref().map(|stack| stack.on.clone()) else { return };
        let Some(category) = on.book.category(id) else { return };
        if self.stack.as_ref().is_some_and(|stack| stack.category.is_some()) {
            self.close_category(host);
        }
        self.base.tell(host, &Act::CategoryRead { book: on.id().to_owned(), category: id.to_owned() });
        let mark = self.base.marks.category_seen(on.id(), id);
        let on_node = on.book.display() == Display::Node;
        let has_list = !on_node || category.display == Display::Index;
        let list = has_list.then(|| {
            let what = What::Category { id: id.to_owned(), on_node };
            let mut list = Index::new(on.clone(), what, mark.open_page);
            self.base.with(host, |room| list.build(room));
            list
        });
        let Some(stack) = &mut self.stack else { return };
        if let Parent::Node(node) = &mut stack.parent {
            node.map = Some(Map::new(id, has_list, &mark));
        }
        stack.category = Some(Shelved { id: id.to_owned(), list });
        // `getSavedOrAddressedEntryOrDefault`.
        let wanted = match &address.entry {
            Some(entry) => Some(entry),
            None if address.ignore_saved_entry => None,
            None => {
                let is_link = |id: &&String| matches!(on.book.entry(id).map(|entry| &entry.kind), Some(EntryKind::CategoryLink(_)));
                mark.open_entry.as_ref().filter(|id| !is_link(id))
            }
        };
        let wanted = wanted.filter(|id| category.entries.contains(id));
        let first = || {
            let entry = category.entry_to_open.as_ref()?;
            let is_read = self.base.marks.books.get(on.id()).is_some_and(|mark| mark.read_entries.contains(entry));
            (!category.open_entry_once || !is_read).then_some(entry)
        };
        if let Some(entry) = wanted.or_else(first).cloned() {
            self.open_entry(host, &entry, address);
        }
        self.base.marks.book(on.id()).open_category = None;
    }

    fn open_entry(&mut self, host: &mut dyn ClientHost, id: &str, address: &Address) {
        let Some(on) = self.stack.as_ref().map(|stack| stack.on.clone()) else { return };
        let Some(entry) = on.book.entry(id).cloned() else { return };
        self.base.tell(host, &Act::EntryRead { book: on.id().to_owned(), entry: id.to_owned() });
        let here = || Address::of(on.id(), Some(&entry.category), None, -1);
        if !entry.is_content() {
            self.links += 1;
            if self.links > MOST_LINKS {
                return log::warn(&format!("The links of book '{}' go round in a circle, at '{id}'.", on.id()));
            }
        }
        match &entry.kind {
            EntryKind::Content { .. } => {
                let saved = self.base.marks.entry_seen(on.id(), &entry.category, id).open_page;
                let mut open = Open::new(on.clone(), entry.clone());
                self.base.with(host, |room| {
                    open.start(room, address, saved);
                    open.build(room);
                });
                let Some(stack) = &mut self.stack else { return };
                stack.entry = Some(open);
                if let Some(category) = &stack.category {
                    self.base.marks.category(on.id(), &category.id).open_entry = None;
                }
            }
            EntryKind::CategoryLink(to) => {
                self.base.remember(here());
                if let Some(to) = to {
                    self.open_book(host, Address::of(on.id(), Some(to), None, -1));
                }
            }
            EntryKind::EntryLink(to) => {
                self.base.remember(here());
                if let Some(to) = to.as_ref().and_then(|to| on.book.entry(to)) {
                    self.open_entry(host, &to.id, &Address::of(on.id(), Some(&to.category), Some(&to.id), -1));
                }
            }
        }
    }

    /// `openEntry` by name.
    fn jump(&mut self, host: &mut dyn ClientHost, to: &Address) {
        self.base.make_now(host);
        if self.is_broken(host, &to.book) {
            return;
        }
        self.close_all(host);
        let exactly = Address::exactly(&to.book, to.category.as_deref(), to.entry.as_deref(), to.page);
        self.open_book(host, Address { display_page: to.display_page, ..exactly });
    }

    fn save_category(&mut self, host: &mut dyn ClientHost, book: &str, id: &str) {
        let mark = self.base.marks.category_seen(book, id);
        let act = Act::SaveCategory {
            book: book.to_owned(),
            category: id.to_owned(),
            scroll: Pair { x: mark.scroll[0], y: mark.scroll[1] },
            zoom: mark.zoom,
            open: mark.open_entry,
            page: mark.open_page,
        };
        self.base.tell(host, &act);
    }

    /// `closeEntryScreen`.
    fn close_entry(&mut self, host: &mut dyn ClientHost, keep_page: bool) {
        let Some(stack) = &mut self.stack else { return };
        let Some(open) = stack.entry.take() else { return };
        let (book, entry) = (stack.on.id().to_owned(), &open.entry);
        self.base.marks.category(&book, &entry.category).open_entry = None;
        self.save_category(host, &book, &entry.category);
        let keep_page = keep_page || self.base.settings.store_last_open_page_when_closing_entry;
        let page = if keep_page { open.kept_page() } else { 0 };
        let mark: &mut EntryMark = self.base.marks.entry(&book, &entry.category, &entry.id);
        mark.open_page = page;
        self.base.tell(host, &Act::SaveEntry { book, entry: entry.id.clone(), page });
        if open.on.book.is_leaflet() {
            self.leave_category(host);
        }
    }

    /// `closeCategoryScreen`.
    fn close_category(&mut self, host: &mut dyn ClientHost) {
        let Some(stack) = &mut self.stack else { return };
        let Some(category) = stack.category.take() else { return };
        let book = stack.on.id().to_owned();
        let mark = self.base.marks.category(&book, &category.id);
        match (&category.list, &stack.parent) {
            (Some(list), _) => mark.open_page = list.open,
            (None, Parent::Node(Node { map: Some(map), .. })) if map.id == category.id => map.save(mark),
            _ => {}
        }
        self.save_category(host, &book, &category.id);
    }

    /// Nothing was under the screen that closed. The original doesn't close the rest then, so the server hears nothing of it.
    fn close_alone(&mut self, host: &mut dyn ClientHost) {
        if self.stack.as_ref().is_some_and(|stack| stack.alone) {
            // The original does this when a book opens the next time.
            self.close_category(host);
            self.stack = None;
        }
    }

    /// `closeParentScreen`.
    fn close_book(&mut self, host: &mut dyn ClientHost) {
        let Some(stack) = self.stack.take() else { return };
        let book = stack.on.id().to_owned();
        let mark = self.base.marks.book(&book);
        if let Parent::Index(list) = &stack.parent {
            mark.open_page = list.open;
        }
        let act = Act::SaveBook { book: book.clone(), open: mark.open_category.clone(), page: mark.open_page };
        self.base.tell(host, &act);
        if host.local_player().is_some() {
            let held = host.local_equipment(EquipmentSlot::MainHand).and_then(|stack| stack.get(&BOOK_ID));
            self.base.tell(host, &Act::BookClosed { off_hand: held != Some(book) });
        }
    }

    /// `closeScreenStack` of an entry.
    fn leave_entry(&mut self, host: &mut dyn ClientHost) {
        let entry = self.stack.as_ref().and_then(|stack| stack.entry.as_ref()).map(|open| open.entry.id.clone());
        self.close_entry(host, true);
        let Some(stack) = &self.stack else { return };
        let Some(category) = &stack.category else { return };
        self.base.marks.category(stack.on.id(), &category.id).open_entry = entry;
        self.leave_category(host);
    }

    /// `closeScreenStack` of a category.
    fn leave_category(&mut self, host: &mut dyn ClientHost) {
        let Some(stack) = &self.stack else { return };
        let (book, category) = (stack.on.id().to_owned(), stack.category.as_ref().map(|category| category.id.clone()));
        self.close_category(host);
        self.base.marks.book(&book).open_category = category;
        self.close_book(host);
    }

    fn close_all(&mut self, host: &mut dyn ClientHost) {
        self.broken = None;
        match &self.stack {
            Some(Stack { entry: Some(_), .. }) => self.leave_entry(host),
            Some(Stack { category: Some(_), .. }) => self.leave_category(host),
            _ => self.close_book(host),
        }
    }
}

/// The game asks whether to open a link, and comes back to the book then.
fn asks_about_link(host: &dyn ClientHost) -> bool {
    host.current_screen().is_some_and(|screen| screen.id == "link_prompt")
}

/// `Screen.defaultHandleGameClickEvent`.
fn clicked(host: &mut dyn ClientHost, click: &TextClick) {
    match click {
        TextClick::OpenUrl(url) => {
            if !host.open_url(url) {
                log::error(&format!("Can't open url for {url}"));
            }
        }
        TextClick::CopyToClipboard(text) => {
            clipboard::copy(host, text);
        }
        _ => {}
    }
}

impl Broken {
    fn draw(&self, canvas: &mut Canvas<'_>) {
        let [width, height] = canvas.screen();
        canvas.shift(((width - super::index::WIDE) / 2) as f32, ((height - 178) / 2) as f32);
        if let Some(on) = &self.on {
            canvas.sprite(&on.looks.get(looks::DOUBLE_PAGE), 0, 0);
        }
        let lines = crate::wrap::split(canvas.host, &self.text, super::index::WIDE - 30);
        for (number, line) in lines.iter().enumerate() {
            canvas.text(line, 15, 15 + 9 * number as i32, 0xFF00_0000, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turning_pages_hides_the_tooltips_of_the_keyboard() {
        let key = |key| Input::Key { key, shift: false, control: false };
        let [arrow, tab, other] = ["key.keyboard.right", "key.keyboard.tab", "key.keyboard.a"].map(key);
        assert!(is_quiet(false, true, arrow));
        assert!(is_quiet(true, true, other));
        assert!(!is_quiet(true, true, tab));
        assert!(!is_quiet(true, false, arrow));
        assert!(!is_quiet(true, true, Input::Click { mouse: [0.0; 2], button: 0 }));
    }
}
