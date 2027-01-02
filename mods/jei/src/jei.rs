//! JEI itself, as other mods and its own parts see it: `IJeiHelpers` and `IJeiRuntime`.
use crate::ingredients::{Ingredients, subtypes::Subtypes};
use crate::mod_names::ModNames;
use mod_api::{Identifier, Text};
use crate::api::{AnyRecipe, FocusGroup, VanillaExtensions};
use crate::vanilla::brewing::Brews;
use crate::overlay::Overlay;
use crate::recipes::Recipes;
use crate::screens::ScreenHandlers;
use crate::transfer::Transfers;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::sync::atomic::{AtomicBool, Ordering};

/// Something to show, as soon as JEI gets to it: `IRecipesGui`.
#[derive(Clone)]
pub enum Action {
    /// The recipes for what is looked up.
    Show(FocusGroup),
    /// Every recipe of these pages.
    ShowPages(Vec<Identifier>),
    /// These recipes of a page, as if this was looked up.
    ShowRecipes(Identifier, Vec<AnyRecipe>, FocusGroup),
}

/// JEI while a world is open.
pub struct Jei {
    ingredients: Ingredients,
    edit_mode: AtomicBool,
    mod_names: ModNames,
    pause: Mutex<PauseKey>,
    recipes: OnceLock<Recipes>,
    transfers: OnceLock<Transfers>,
    screens: OnceLock<ScreenHandlers>,
    actions: Mutex<Vec<Action>>,
    extensions: OnceLock<VanillaExtensions>,
    brews: Brews,
    overlay: Overlay,
}

/// The key that stops slots from changing.
#[derive(Clone, Default)]
pub(crate) struct PauseKey {
    /// What the player calls it, when it is bound to one.
    pub name: Option<Text>,
    /// Whether it is held.
    pub down: bool,
}

impl PauseKey {
    /// Whether it is held.
    pub fn is_down(&self) -> bool {
        self.down
    }
}

impl Jei {
    pub(crate) fn new(subtypes: Arc<Subtypes>) -> Self {
        Self { ingredients: Ingredients::new(subtypes), edit_mode: AtomicBool::new(false), mod_names: ModNames::default(), pause: Mutex::default(), recipes: OnceLock::new(), transfers: OnceLock::new(), screens: OnceLock::new(), actions: Mutex::default(), extensions: OnceLock::new(), brews: Brews::default(), overlay: Overlay::default() }
    }
    /// `getIngredientManager`: everything JEI can show.
    pub fn ingredients(&self) -> &Ingredients {
        &self.ingredients
    }
    /// `getRecipeManager`: every page and every recipe. It is there from
    /// [`Plugin::register_advanced`](crate::api::Plugin::register_advanced) on.
    pub fn recipes(&self) -> &Recipes {
        self.recipes.get().expect("the recipe manager isn't made yet")
    }
    pub(crate) fn set_recipes(&self, recipes: Recipes) {
        assert!(self.recipes.set(recipes).is_ok(), "the recipe manager is made once");
    }
    /// Moving recipes into the open window: `IRecipeTransferManager`.
    pub fn transfers(&self) -> &Transfers {
        self.transfers.get_or_init(Transfers::default)
    }
    pub(crate) fn set_transfers(&self, transfers: Transfers) {
        assert!(self.transfers.set(transfers).is_ok(), "the transfer handlers are gathered once");
    }
    /// What mods said about screens: `getScreenHelper`.
    pub fn screens(&self) -> &ScreenHandlers {
        self.screens.get_or_init(ScreenHandlers::default)
    }
    pub(crate) fn set_screens(&self, screens: ScreenHandlers) {
        assert!(self.screens.set(screens).is_ok(), "the screen handlers are gathered once");
    }
    fn act(&self, action: Action) {
        self.actions.lock().unwrap_or_else(PoisonError::into_inner).push(action);
    }
    /// How mods show their own kinds of recipe on Minecraft's pages.
    pub(crate) fn extensions(&self) -> &VanillaExtensions {
        self.extensions.get_or_init(VanillaExtensions::default)
    }
    pub(crate) fn set_extensions(&self, extensions: VanillaExtensions) {
        assert!(self.extensions.set(extensions).is_ok(), "the extensions are gathered once");
    }
    /// How many brews each potion takes.
    pub(crate) fn brews(&self) -> &Brews {
        &self.brews
    }
    /// Everything that is to be shown since the last time.
    pub(crate) fn take_actions(&self) -> Vec<Action> {
        std::mem::take(&mut *self.actions.lock().unwrap_or_else(PoisonError::into_inner))
    }
    /// `IRecipesGui.show`: opens the recipes for something.
    pub fn show(&self, focuses: impl Into<FocusGroup>) {
        self.act(Action::Show(focuses.into()));
    }
    /// `IRecipesGui.showTypes`: opens these pages with all their recipes.
    pub fn show_pages(&self, pages: Vec<Identifier>) {
        self.act(Action::ShowPages(pages));
    }
    /// `IRecipesGui.showRecipes`: opens these recipes of a page.
    pub fn show_recipes(&self, page: Identifier, recipes: Vec<AnyRecipe>, focuses: impl Into<FocusGroup>) {
        self.act(Action::ShowRecipes(page, recipes, focuses.into()));
    }
    /// JEI's lists, as the player sees them: the search, the bookmarks, and what the mouse is on.
    pub fn overlay(&self) -> &Overlay {
        self.overlay.want()
    }
    /// The same for JEI's own use: it doesn't count as someone who asks.
    pub(crate) fn overlay_for_ui(&self) -> &Overlay {
        &self.overlay
    }
    /// `getModIdHelper`: the names of mods.
    pub fn mod_names(&self) -> &ModNames {
        &self.mod_names
    }
    /// `isHideModeEnabled`: whether the player is choosing what to hide.
    pub fn edit_mode(&self) -> bool {
        self.edit_mode.load(Ordering::Relaxed)
    }
    pub(crate) fn set_edit_mode(&self, on: bool) {
        self.edit_mode.store(on, Ordering::Relaxed);
    }
    pub(crate) fn pause_key(&self) -> PauseKey {
        self.pause.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
    pub(crate) fn set_pause_key(&self, key: PauseKey) {
        *self.pause.lock().unwrap_or_else(PoisonError::into_inner) = key;
    }
}

static RUNNING: Mutex<Option<Arc<Jei>>> = Mutex::new(None);

/// JEI, while a world is open and it has started.
pub fn running() -> Option<Arc<Jei>> {
    RUNNING.lock().unwrap_or_else(PoisonError::into_inner).clone()
}
pub(crate) fn set_running(jei: Option<Arc<Jei>>) {
    *RUNNING.lock().unwrap_or_else(PoisonError::into_inner) = jei;
}
