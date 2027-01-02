//! What a player's own game knows of the books, and hears from the server.
use super::room::{Clock, Go, Me, Room};
use super::settings::Settings;
use crate::ids;
use crate::items;
use crate::json::Result;
use crate::log;
use crate::markdown::{Paragraph, Pen};
use crate::marks::{Address, MARKS, Marks, RESEARCH};
use crate::model::link::Books;
use crate::model::problem::Problems;
use crate::model::{Book, Words};
use crate::network::{Act, Known, Puzzle};
use crate::recipes::Recipes;
use crate::research::state::State;
use crate::shelf::{Making, Parts, Shelf};
use mod_api::text::TextHover;
use mod_api::{ClientHost, Holder, ItemStack, OwnerAttachmentType, PlayerRef, ToServer};
use std::collections::HashMap;
use std::sync::Arc;

/// The books are made this many ticks after the last thing they need came, because it all comes at about the same time.
const WAIT: i64 = 5;

/// What is new since the tick before.
#[derive(Clone, Copy, Debug, Default)]
pub struct News {
    pub books: bool,
    pub research: bool,
    pub marks: bool,
}

#[derive(Default)]
pub struct Base {
    pub me: Me,
    pub shelf: Arc<Shelf>,
    /// What the server sent to make books of, and when that is done.
    pub puzzle: Puzzle,
    parts: Option<Arc<Parts>>,
    due: Option<i64>,
    made: bool,
    pub marks: Marks,
    /// As the server last told them.
    told: Marks,
    pub state: State,
    pub settings: Arc<Settings>,
    /// Whether the books are in the game's own letters. As in the original this is only found out when they are made.
    game_letters: bool,
    pub clock: Clock,
    pub size: [i32; 2],
    pub history: HashMap<String, Vec<Address>>,
    pub goes: Vec<Go>,
    turned: i64,
    debug: bool,
    pub alone: bool,
    pub server: Option<Arc<ToServer<Act>>>,
}

/// What the server last told of a player, when it is something else than `before`.
fn heard<T: Clone + PartialEq + Send + Sync + 'static>(
    host: &mut dyn ClientHost,
    kind: &OwnerAttachmentType<T>,
    name: &str,
    player: u128,
    before: &T,
) -> Option<T> {
    // The value as it is kept is looked at first: that copies nothing.
    let kept = host.attachments().decoded(Holder::Player(player), ids::ID, name).ok().flatten();
    if kept.is_some_and(|kept| kept.downcast_ref::<T>().is_some_and(|kept| kept == before)) {
        return None;
    }
    kind.get_existing(host.attachments(), player).ok().flatten().filter(|now| now != before)
}

impl Base {
    pub fn with<R>(&mut self, host: &dyn ClientHost, act: impl FnOnce(&mut Room<'_>) -> R) -> R {
        let (shelf, game_letters, history) = (self.shelf.clone(), self.game_letters, &self.history);
        let write = |book: &Book, text: &str| {
            let text = host.text_string(&super::room::word(text)).unwrap_or_default();
            let problems = Problems::default();
            let find = |id: &str| shelf.book(id).cloned();
            let lines = written(host, game_letters, book, &find, &text, &problems).unwrap_or_default();
            Words::Rendered { key: String::new(), lines }
        };
        act(&mut Room {
            me: &self.me,
            host,
            shelf: &shelf,
            marks: &mut self.marks,
            state: &self.state,
            settings: &self.settings,
            game_letters,
            clock: self.clock,
            size: self.size,
            history: &|book| history.get(book).map_or(0, Vec::len),
            goes: &mut self.goes,
            turned: &mut self.turned,
            debug: &mut self.debug,
            write: &write,
        })
    }

    pub fn tell(&self, host: &mut dyn ClientHost, act: &Act) {
        if let Some(server) = &self.server
            && let Err(why) = server.send(host, act)
        {
            log::warn(&format!("The server wasn't told something: {why:?}"));
        }
    }

    /// `pushHistory`.
    pub fn remember(&mut self, place: Address) {
        if !place.book.is_empty() {
            self.history.entry(place.book.clone()).or_default().push(place);
        }
    }

    // What comes from the server.

    pub fn library(&mut self, at: i32, of: i32, bytes: &[u8]) {
        if let Some(parts) = self.puzzle.add(at, of, bytes) {
            self.parts = Some(Arc::new(parts));
            self.soon();
        }
    }

    pub fn known(&mut self, host: &dyn ClientHost, all: &[Known]) {
        let read = |known: &Known| {
            let title = host.text_from_json(&known.title).ok()??;
            let icon = host.item_from_json(&known.icon).ok()??;
            Some((known.id.clone(), (title, icon)))
        };
        self.me.advancements = all.iter().filter_map(read).collect();
    }

    /// Something that books are made of changed.
    pub fn soon(&mut self) {
        self.due = Some(self.clock.ticks + WAIT);
    }

    pub fn leave(&mut self) {
        let (settings, server) = (self.settings.clone(), self.server.take());
        // The original keeps what the player went through until the game stops.
        let history = std::mem::take(&mut self.history);
        *self = Base { settings, server, history, clock: self.clock, size: self.size, ..Base::default() };
    }

    /// `safeguardBooksBuilt`.
    pub fn make_now(&mut self, host: &dyn ClientHost) {
        if self.due.is_some() || !self.made {
            self.make(host);
        }
    }

    fn make(&mut self, host: &dyn ClientHost) {
        let Some(parts) = self.parts.clone() else { return };
        (self.due, self.made) = (None, true);
        let recipes = Recipes::new(host);
        let game_letters = super::room::wants_game_letters(host, &self.settings);
        self.game_letters = game_letters;
        let making = Making {
            host,
            recipes: &recipes,
            say: &|text| host.text_string(text).unwrap_or_default(),
            render: Some(&|book, books, text, problems| written(host, game_letters, book, books, text, problems)),
            sent: !self.alone,
        };
        self.shelf = Arc::new(Shelf::new(&parts, &making));
    }

    /// Before every frame.
    pub fn new_frame(&mut self, partial: f32) {
        let before = self.clock.total();
        self.clock.partial = partial;
        self.clock.delta = self.clock.total() - before;
    }

    pub fn tick(&mut self, host: &mut dyn ClientHost) -> News {
        let mut news = News::default();
        self.clock.ticks += 1;
        self.clock.partial = 0.0;
        self.alone = host.client_session().client_server().is_some_and(|server| server.integrated_local);
        if self.due.is_some_and(|due| due <= self.clock.ticks) {
            self.make(host);
            news.books = true;
        }
        let Some(player) = host.local_player().map(PlayerRef::uuid) else { return news };
        if let Some(state) = heard(host, &RESEARCH, "research", player, &self.state) {
            self.state = state;
            news.research = true;
        }
        if let Some(told) = heard(host, &MARKS, "book_states", player, &self.told) {
            if self.alone {
                self.marks.follow(&self.told, &told);
            } else {
                // All of it: on a server the original leaves out what was read, unlocked and used (B35).
                self.marks = told.clone();
            }
            self.told = told;
            news.marks = true;
        }
        news
    }
}

/// `BookTextRenderer.render` with what the game knows.
fn written(
    host: &dyn ClientHost,
    game_letters: bool,
    book: &Book,
    books: Books<'_>,
    text: &str,
    problems: &Problems,
) -> Result<Vec<Paragraph>> {
    let item = |text: &str| -> Result<(ItemStack, String)> {
        let stack = host.item_from_snbt(&items::given(text)?).ok_or_else(|| format!("Unknown item '{text}'"))?;
        let name = host.hover_name(&ItemStack::of(stack.item()));
        Ok((stack, name))
    };
    let hover = |stack: &ItemStack| -> TextHover { items::hover(host, stack) };
    let font = super::room::safe_font(game_letters, &book.font);
    Ok(Pen { book, books, problems, item: &item, hover: &hover, font }.write(text))
}
