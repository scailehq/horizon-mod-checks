//! The books in a player's own game.
pub mod assoc;
pub mod canvas;
pub mod clipboard;
pub mod desk;
pub mod entry;
pub mod grown;
pub mod index;
pub mod lines;
pub mod links;
pub mod mine;
pub mod node;
pub mod pages;
pub mod preview;
pub mod room;
pub mod rows;
pub mod scholar;
pub mod settings;
pub mod side;
pub mod stage;
pub mod tip;
pub mod toast;
pub mod widget;
pub mod words;

use crate::engine;
use crate::item::{self, BOOK_ID};
use crate::log;
use crate::marks::Address;
use crate::multiblock::Multiblock;
use crate::network::{Act, Told};
use crate::shelf::Shelf;
use crate::spoken;
use canvas::Canvas;
use desk::{Desk, Input};
use mod_api::{
    ClientHost, DrawContext, Flow, RenderTooltipGatherComponentsEvent, ScreenCharTypedPreEvent, ScreenKeyPressedPreEvent, ScreenMouseButtonPressedPreEvent,
    ScreenMouseDraggedPreEvent, ScreenMouseScrolledPreEvent, ScreenRenderPostEvent, Text, ToServer, TooltipComponentDrawEvent,
};
use room::Go;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};

/// What the game's hooks talk to.
#[derive(Default)]
pub struct Client {
    desk: Mutex<Desk>,
    /// On its own, because the game asks for the name of a book while something of ours is drawn.
    shelf: RwLock<Arc<Shelf>>,
    /// Another mod shows a window of its own over the book, such as JEI.
    covered: AtomicBool,
}

impl Client {
    fn desk(&self) -> MutexGuard<'_, Desk> {
        self.desk.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn shelf(&self) -> Arc<Shelf> {
        self.shelf.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn share(&self, desk: &Desk) {
        let mut shelf = self.shelf.write().unwrap_or_else(PoisonError::into_inner);
        if !Arc::ptr_eq(&shelf, &desk.base.shelf) {
            *shelf = desk.base.shelf.clone();
            engine::set_looks(shelf.books.iter().map(|book| (book.id.clone(), book.model.clone())).collect());
        }
    }

    pub fn connect(&self, server: ToServer<Act>) {
        self.desk().base.server = Some(Arc::new(server));
    }

    pub fn hear(&self, host: &mut dyn ClientHost, told: Told) {
        let mut desk = self.desk();
        match told {
            Told::Library { at, of, bytes } => desk.base.library(at.0, of.0, &bytes),
            Told::Advancements { all } => desk.base.known(host, &all),
            Told::May { grant } => desk.base.me.may_grant = grant,
            Told::OpenBook { book } => desk.base.goes.push(Go::Book(Address::of(&book, None, None, -1))),
            Told::News { all } => {
                if desk.base.settings.show_research_toasts {
                    toast::heard(host, &desk.base.shelf.research, &all);
                }
            }
            Told::ReloadResources => {
                desk.reloads = true;
                engine::reload_packs();
            }
        }
    }

    /// `openBook` for whoever uses the item.
    pub fn open(&self, book: &str) {
        self.desk().base.goes.push(Go::Book(Address::of(book, None, None, -1)));
    }

    pub fn preview(&self) -> Option<crate::api::Preview> {
        self.desk().preview.told()
    }

    /// `MultiblockPreviewRenderer.setMultiblock`.
    pub fn show_preview(&self, multiblock: Arc<Multiblock>, name: Text, layers: bool) {
        self.desk().preview.set(multiblock, name, layers);
    }

    /// Recipes came: the books are made with them.
    pub fn recipes_came(&self) {
        self.desk().base.soon();
    }

    /// The game's files or its language changed.
    pub fn new_files(&self, host: &mut dyn ClientHost) {
        let mut desk = self.desk();
        if std::mem::take(&mut desk.reloads) {
            desk.base.tell(host, &Act::ResourcesReloaded);
        }
        desk.new_files();
        desk.base.soon();
    }

    pub fn leave(&self) {
        let mut desk = self.desk();
        desk.leave();
        self.share(&desk);
    }

    pub fn tick(&self, host: &mut dyn ClientHost) {
        let mut desk = self.desk();
        desk.tick(host);
        self.share(&desk);
        // In a world on this computer the server's side writes them down.
        if !desk.base.alone {
            log::print();
        }
    }

    pub fn frame(&self, host: &mut dyn ClientHost, partial: f32) {
        let mut desk = self.desk();
        desk.frame(host, partial);
        self.share(&desk);
    }

    /// Before a screen is drawn, after every other mod had its say.
    pub fn cover(&self, host: &dyn ClientHost, covered: bool) {
        let covered = covered && desk::is_ours(host);
        if self.covered.swap(covered, Ordering::Relaxed) != covered {
            self.desk().cover(host, covered);
        }
    }

    pub fn draw(&self, host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
        if desk::is_ours(host) && !self.covered.load(Ordering::Relaxed) {
            self.desk().draw(host, &mut *event.draw, event.screen.mouse, spoken::was_keyboard());
        }
    }

    /// The tooltip of an item is being made.
    pub fn gather(&self, host: &dyn ClientHost, event: &mut RenderTooltipGatherComponentsEvent<'_>) {
        let desk = &mut *self.desk();
        desk.assoc.gather(host, &desk.base, event.stack, event.elements);
        // NeoForge does this for everything. Here only for what this mod shows something on.
        if event.stack.get(&BOOK_ID).is_some() || item::is_ours(host, event.stack) || desk.assoc.shows() {
            tip::break_up(host, event);
        }
    }

    pub fn draw_hint(&self, host: &dyn ClientHost, event: &mut TooltipComponentDrawEvent<'_>) {
        let desk = &mut *self.desk();
        let at = event.origin.map(|side| side as i32);
        desk.assoc.draw(&mut Canvas::new(host, &mut *event.draw, &desk.pictures), at);
    }

    /// One of our messages in the corner.
    pub fn draw_toast(&self, host: &dyn ClientHost, draw: &mut dyn DrawContext) {
        let Some((toast, [x, y])) = engine::drawn_toast() else { return };
        let desk = self.desk();
        let mut canvas = Canvas::new(host, draw, &desk.pictures);
        canvas.shift(x, y);
        toast.draw(&mut canvas);
    }

    // A structure in the world.

    /// Before a picture of the world is made.
    pub fn look(&self, host: &dyn ClientHost) {
        let desk = &mut *self.desk();
        desk.preview.look(host, desk.base.clock);
    }

    /// Over the game, below what stands there for a boss.
    pub fn draw_hud(&self, host: &dyn ClientHost, draw: &mut dyn DrawContext) {
        let desk = &mut *self.desk();
        desk.preview.draw(host, draw, desk.base.clock);
    }

    /// A click on a block by the player of this game. True when it puts a structure there.
    pub fn puts(&self, at: [i32; 3], direction: Option<&str>) -> bool {
        self.desk().preview.click(at, direction)
    }

    pub fn has_put(&self) -> bool {
        self.desk().preview.has_clicked()
    }

    fn take(&self, host: &dyn ClientHost, input: Input<'_>) -> Flow {
        if !desk::is_ours(host) || self.covered.load(Ordering::Relaxed) {
            return Flow::Continue;
        }
        self.desk().take(host, input);
        Flow::Cancel
    }

    pub fn press(&self, host: &dyn ClientHost, event: &ScreenMouseButtonPressedPreEvent<'_>) -> Flow {
        self.take(host, Input::Click { mouse: event.screen.mouse, button: event.button })
    }

    pub fn drag(&self, host: &dyn ClientHost, event: &ScreenMouseDraggedPreEvent<'_>) -> Flow {
        self.take(host, Input::Drag { button: event.button, by: event.delta })
    }

    pub fn wheel(&self, host: &dyn ClientHost, event: &ScreenMouseScrolledPreEvent<'_>) -> Flow {
        self.take(host, Input::Wheel { mouse: event.screen.mouse, by: event.scroll[1] })
    }

    pub fn key(&self, host: &dyn ClientHost, event: &ScreenKeyPressedPreEvent<'_>) -> Flow {
        let (shift, control) = (event.modifiers & 1 != 0, event.modifiers & 2 != 0);
        let flow = self.take(host, Input::Key { key: event.key, shift, control });
        // Pictures of the screen, the whole window and the narrator are the game's own business.
        if belongs_to_the_game(event.key, control) { Flow::Continue } else { flow }
    }

    pub fn typed(&self, host: &dyn ClientHost, event: &ScreenCharTypedPreEvent<'_>) -> Flow {
        self.take(host, Input::Letter(event.c))
    }
}

/// F1 to F12, and the narrator with control and B.
fn belongs_to_the_game(key: &str, control: bool) -> bool {
    let key = key.trim_start_matches("key.keyboard.");
    key.strip_prefix('f').is_some_and(|number| number.parse::<u8>().is_ok()) || control && key == "b"
}
