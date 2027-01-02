//! What every screen of a book can ask and do.
use super::canvas::Canvas;
use super::settings::Settings;
use crate::looks::Looks;
use crate::marks::{Address, Marks};
use crate::model::{Book, Words};
use crate::network::Act;
use crate::research::state::State;
use crate::shelf::{Eyes, Shelf};
use mod_api::{ClientHost, ItemStack, SoundPlay, Text};
use mod_api::text::TextClick;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// `ClientTicks`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Clock {
    pub ticks: i64,
    pub partial: f32,
    /// How much later it is than at the picture before.
    pub delta: f32,
}

impl Clock {
    pub fn total(self) -> f32 {
        self.ticks as f32 + self.partial
    }
}

/// The lists that open over a book.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum List {
    Search,
    Bookmarks,
    Unlocked,
}

/// What a screen wants to happen once it is done with a click or a key. `BookGuiManager` does it.
#[derive(Clone, Debug, PartialEq)]
pub enum Go {
    Tell(Act),
    /// `openBook`.
    Book(Address),
    /// `openCategory`.
    Category(String, Address),
    /// `openEntry` with a click in the open book.
    Entry(String, Address),
    /// `openEntry` by name: closes what is open first.
    Jump(Address),
    /// The same, and then a tab of it.
    JumpToTab(Address, usize),
    Show(List),
    /// The list on top goes away.
    Pop,
    /// `pushHistory`.
    Remember(Address),
    /// `back` of an entry or a list.
    Back,
    /// `closeEntryScreen`, `closeCategoryScreen`.
    CloseEntry,
    CloseCategory,
    /// `closeScreenStack` of the entry, category or book, and `closeAll`.
    LeaveEntry,
    LeaveCategory,
    LeaveBook,
    CloseAll,
    /// Something that the game itself does with a click on a text.
    Click(TextClick),
    /// `MultiblockPreviewRenderer.setMultiblock`.
    Preview { multiblock: String, name: Text, layers: bool },
    /// `BookFeedback.showLookup`: the recipes for an item, or what it is used for.
    Lookup { stack: ItemStack, uses: bool },
}

/// What only the server knows of a player, and tells their game.
#[derive(Default)]
pub struct Me {
    /// `canGrantFacts`: whether they may use the commands of a gamemaster.
    pub may_grant: bool,
    /// The title and picture of every advancement that research waits for.
    pub advancements: std::collections::HashMap<String, (Text, ItemStack)>,
}

pub struct Room<'a> {
    pub me: &'a Me,
    pub host: &'a dyn ClientHost,
    pub shelf: &'a Arc<Shelf>,
    pub marks: &'a mut Marks,
    pub state: &'a State,
    pub settings: &'a Settings,
    /// The books are in the game's own letters.
    pub game_letters: bool,
    pub clock: Clock,
    /// Of the window.
    pub size: [i32; 2],
    /// How many entries the player can go back in a book.
    pub history: &'a dyn Fn(&str) -> usize,
    pub goes: &'a mut Vec<Go>,
    /// When a page was heard to turn.
    pub turned: &'a mut i64,
    /// `BookDebugOverlay`: shows where texts may stand.
    pub debug: &'a mut bool,
    /// Makes paragraphs of a text that isn't in the files of a book.
    pub write: &'a dyn Fn(&Book, &str) -> Words,
}

impl Room<'_> {
    pub fn go(&mut self, go: Go) {
        self.goes.push(go);
    }

    pub fn eyes<'b>(&'b self, book: &'b Book) -> Eyes<'b> {
        self.shelf.eyes(book, self.state)
    }

    pub fn shift(&self) -> bool {
        self.host.modifiers().bits & 1 != 0
    }

    /// `BookDebugOverlay.toggle`.
    pub fn is_debug_key(&mut self, key: &str) -> bool {
        let wanted = key == "key.keyboard.f6" && self.settings.debug_overlay;
        if wanted {
            *self.debug = !*self.debug;
        }
        wanted
    }

    /// `safeFont`: a book's own letters don't have every language.
    pub fn font(&self, font: &str) -> String {
        safe_font(self.game_letters, font)
    }

    /// `playTurnPageSound`.
    pub fn turn_page(&mut self, book: &Book) {
        if self.clock.ticks - *self.turned > 6 {
            let mut sound = SoundPlay::ui(&book.turn_page_sound);
            sound.pitch = (0.7 + f64::from(chance(self.host)) * 0.3) as f32;
            self.host.play_local_sound(&sound, 0);
            *self.turned = self.clock.ticks;
        }
    }

    /// `keyInventory.matches`.
    pub fn is_inventory_key(&self, key: &str) -> bool {
        self.host.all_keybinds().iter().any(|bound| bound.id == "key.inventory" && bound.key == key)
    }
}

/// `useFallbackFont`.
pub fn wants_game_letters(host: &dyn ClientHost, settings: &Settings) -> bool {
    host.client_session().client_language().is_some_and(|language| settings.font_fallback_locales.contains(&language))
}

pub fn safe_font(game_letters: bool, font: &str) -> String {
    if game_letters { "minecraft:default".to_owned() } else { font.to_owned() }
}

/// `Math.random`. It only makes a sound a little different, and lets an animal look to some side.
pub(super) fn chance(host: &dyn ClientHost) -> f32 {
    static ASKED: AtomicU64 = AtomicU64::new(0);
    let asked = ASKED.fetch_add(1, Ordering::Relaxed);
    let mut seed = host.millis().wrapping_add(asked << 40).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    seed ^= seed >> 32;
    (seed & 0xFF_FFFF) as f32 / 16_777_216.0
}

/// A book with its pictures.
#[derive(Clone)]
pub struct Dressed {
    pub book: Arc<Book>,
    pub looks: Arc<Looks>,
}

impl Dressed {
    pub fn id(&self) -> &str {
        &self.book.id
    }

    /// `drawUnreadIndicator`.
    pub fn unread(&self, canvas: &mut Canvas<'_>, x: i32, y: i32, hovered: bool) {
        canvas.sprite(&self.looks.button(crate::looks::UNREAD, hovered), x, y);
    }

    /// `drawLock`.
    pub fn lock(&self, canvas: &mut Canvas<'_>, x: i32, y: i32, tint: u32) {
        canvas.sprite_tinted(&self.looks.get(crate::looks::LOCK), x - 2, y, tint);
    }

    /// `drawTitleSeparator`.
    pub fn separator(&self, canvas: &mut Canvas<'_>, x: i32, y: i32) {
        let sprite = self.looks.get(crate::looks::TITLE_SEPARATOR);
        canvas.sprite_tinted(&sprite, x - sprite.width / 2, y, super::canvas::color(0.8, 1.0, 1.0, 1.0));
    }
}

/// `Component.translatable`.
pub fn word(key: &str) -> Text {
    Text::translate(key.to_owned(), Vec::new())
}

pub fn in_font(mut text: Text, font: &str) -> Text {
    text.style.font = Some(font.to_owned());
    text
}
