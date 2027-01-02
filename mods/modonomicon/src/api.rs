//! What other mods use: pages of their own kind, structures, and items of their own that open a book. This is the
//! original's `ModonomiconAPI`, `BookPageTypeRegistry`, `PageRendererRegistry` and `ModonomiconCustomItemBase`.
//!
//! Books, structures and research of another mod need no code: they are files in `data/<mod>/modonomicon/`.
use crate::client::Client;
use crate::game::Game;
use crate::item::Part;
use crate::multiblock::Spot;
use crate::server::Server;
use mod_api::text::TextStyle;
use mod_api::{
    BlockState, ClientHost, Host, HostSide, InteractionResult, ItemNameEvent, ItemPart, ItemStack, Recipe, ServerHost,
    Text, TooltipEvent, UseItemEvent,
};
use std::any::Any;
use std::sync::{Arc, PoisonError, RwLock, Weak};

pub use crate::client::pages::{HIGH as PAGE_HEIGHT, Pen, WIDE as PAGE_WIDTH};
pub use crate::markdown::link;
pub use crate::multiblock::{Kind, Matcher, Multiblock, Place, Rotation};

/// The pictures of a book's theme that a page can use, `BookContentTheme`.
pub mod art {
    pub use crate::looks::{
        Art, CRAFTING, CRAFTING_ARROW, CRAFTING_GRID, CRAFTING_SLOT, MEDIA_FRAME, PROCESSING, SHAPELESS, SMITHING, SPOTLIGHT,
    };
}

// Pages.

/// What a page shows of one recipe.
#[derive(Clone)]
pub struct View {
    /// What it makes. The first one gives the page its title when the file has none.
    pub result: Vec<ItemStack>,
    /// Whatever the page needs to draw it.
    pub data: Arc<dyn Any + Send + Sync>,
}

/// One page of another mod's kind, with room for two recipes and a text: `BookRecipePage` and `BookRecipePageRenderer`.
///
/// The titles, the recipes' names, the text and its links are read and shown by this mod.
pub trait RecipePage: Send + Sync + 'static {
    /// `getRecipeHeight`.
    fn height(&self) -> i32;

    /// `getRecipeDisplayEntry`. `recipe` is the one that the page names, None when it names none or there is no such recipe,
    /// and `second` tells which of the two it is. The server and the player's game both ask. Without an answer for the first
    /// one the page says that the recipe is missing.
    fn view(&self, host: &dyn Host, recipe: Option<&Recipe>, second: bool) -> Option<View>;

    /// `getTabIcon`: the page's picture when it is a tab.
    fn icon(&self, view: &View) -> Option<ItemStack> {
        view.result.first().cloned()
    }

    /// `drawRecipe`. `at` is where the original draws this one, `second` tells which of the two it is. The title isn't
    /// drawn yet: [`Pen::title`] does that.
    fn draw(&self, pen: &mut Pen<'_, '_, '_>, view: &View, at: [i32; 2], second: bool);

    /// `getClickedComponentStyleAt`: a link of its own under the mouse, such as one of [`link`].
    fn style_at(&self, _host: &dyn ClientHost, _view: &View, _mouse: [f32; 2]) -> Option<TextStyle> {
        None
    }
}

/// Makes a page of its JSON.
pub type ReadPage = fn(&dyn Host, &str) -> Result<Arc<dyn RecipePage>, String>;

static PAGES: RwLock<Vec<(String, ReadPage)>> = RwLock::new(Vec::new());

/// Books can have pages of this `type` from now on. `register` is the place for it. The same name again takes its place.
pub fn add_page(kind: &str, read: ReadPage) {
    let mut pages = PAGES.write().unwrap_or_else(PoisonError::into_inner);
    pages.retain(|(there, _)| there != kind);
    pages.push((kind.to_owned(), read));
}

/// The page that somebody's kind makes of this JSON. None when nobody added such a kind.
pub(crate) fn read_page(host: &dyn Host, kind: &str, json: &str) -> Option<Result<Arc<dyn RecipePage>, String>> {
    let pages = PAGES.read().unwrap_or_else(PoisonError::into_inner);
    let read = pages.iter().find(|(there, _)| there == kind)?.1;
    drop(pages);
    Some(read(host, json))
}

// What runs now.

type Running = (Weak<Server>, Weak<Client>);

static RUNNING: RwLock<Option<Running>> = RwLock::new(None);

pub(crate) fn runs(server: &Arc<Server>, client: &Arc<Client>) {
    *RUNNING.write().unwrap_or_else(PoisonError::into_inner) = Some((Arc::downgrade(server), Arc::downgrade(client)));
}

fn server() -> Option<Arc<Server>> {
    RUNNING.read().unwrap_or_else(PoisonError::into_inner).as_ref()?.0.upgrade()
}

fn client() -> Option<Arc<Client>> {
    RUNNING.read().unwrap_or_else(PoisonError::into_inner).as_ref()?.1.upgrade()
}

// Structures.

/// `getMultiblock` on the server.
pub fn multiblock(host: &dyn ServerHost, id: &str) -> Option<Arc<Multiblock>> {
    server()?.made(host).shelf.multiblocks.get(id).cloned()
}

/// `getMultiblock` in a player's own game.
pub fn multiblock_seen(_: &dyn ClientHost, id: &str) -> Option<Arc<Multiblock>> {
    client()?.shelf().multiblocks.get(id).cloned()
}

impl Multiblock {
    /// `validate` in the game: how it stands with its middle at `anchor`. None when it doesn't.
    pub fn stands(&self, host: &dyn Host, anchor: Place, world: &dyn Fn(Place) -> BlockState) -> Option<Rotation> {
        self.validate(anchor, world, &Game(host)).unwrap_or_else(|why| {
            crate::log::error(&format!("{}: {why}", self.id));
            None
        })
    }
}

impl Spot {
    /// `SimulateResult.test`.
    pub fn is_built(&self, host: &dyn Host, rotation: Rotation, world: &dyn Fn(Place) -> BlockState) -> bool {
        self.fits(rotation, world, &Game(host)).unwrap_or_else(|why| {
            crate::log::error(&why);
            false
        })
    }
}

impl Matcher {
    /// `getDisplayedState`: what to put there, before it is turned. None is air.
    pub fn block(&self, host: &dyn Host, ticks: i64) -> Option<BlockState> {
        self.shown(ticks, &Game(host))
    }

    /// `getStatePredicate`.
    pub fn takes(&self, host: &dyn Host, state: BlockState) -> bool {
        self.fits(state, &Game(host)).unwrap_or(false)
    }
}

/// `MultiblockPreviewData`: the structure that shows in the world.
#[derive(Clone, Debug)]
pub struct Preview {
    pub multiblock: Arc<Multiblock>,
    /// None while it isn't over a block.
    pub anchor: Option<Place>,
    pub facing: Rotation,
    /// The player put it there. Until then it follows the mouse.
    pub is_anchored: bool,
    pub layer_by_layer: bool,
}

/// `getCurrentPreviewMultiblock`. Not while a page is drawn.
pub fn preview(_: &dyn ClientHost) -> Option<Preview> {
    client()?.preview()
}

/// `MultiblockPreviewRenderer.setMultiblock`: shows it in the world, or takes it away when it shows already. Not while a
/// page is drawn.
pub fn show_preview(_: &dyn ClientHost, multiblock: Arc<Multiblock>, name: Text, layer_by_layer: bool) {
    if let Some(client) = client() {
        client.show_preview(multiblock, name, layer_by_layer);
    }
}

// Books.

/// `openBook` for the player of this game. Not while a page is drawn.
pub fn open_book(_: &dyn ClientHost, book: &str) {
    if let Some(client) = client() {
        client.open(book);
    }
}

/// `ModonomiconCustomItemBase`: an item of another mod that is always the same book. Give it to `registrar.item_part`.
pub struct BookItem(pub &'static str);

impl BookItem {
    fn part(&self) -> Option<Part> {
        Some(Part { server: server()?, client: client()? })
    }
}

#[mod_api::horizon_part]
impl ItemPart for BookItem {
    fn use_item(&self, host: HostSide<'_>, event: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        Some(self.part()?.open(host, event, Some(self.0)))
    }

    fn item_name(&self, _: &dyn Host, event: &mut ItemNameEvent<'_>) {
        if let Some(part) = self.part() {
            part.name(event, Some(self.0));
        }
    }

    fn tooltip(&self, host: &dyn ClientHost, event: &mut TooltipEvent<'_>) {
        if let Some(part) = self.part() {
            part.tell(host, event, Some(self.0));
        }
    }
}
