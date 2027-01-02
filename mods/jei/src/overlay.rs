//! What JEI shows, for other mods: `IIngredientFilter`, `IIngredientListOverlay`, `IBookmarkOverlay`,
//! `IBookmarkManager`, `IEditModeConfig` and `IRecipesGui.getIngredientUnderMouse`.
use crate::api::*;
use crate::config::file::Shared;
use crate::input;
use crate::list::element::Bookmark;
use crate::list::keep::{HideList, HideMode};
use mod_api::{ClientHost, ClientModifiers, Identifier, Text};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

/// Something another mod wants, for the next tick or frame.
pub(crate) enum Ask {
    /// Search for this.
    Search(String),
    /// Keep a bookmark.
    Add(Arc<Bookmark>),
    /// Take it away.
    Remove(Arc<Bookmark>),
    /// Something was hidden, or is shown again.
    HidingChanged,
}

/// What of JEI is on the screen.
#[derive(Clone, Default)]
pub(crate) struct Seen {
    pub shown: bool,
    pub focused: bool,
    pub visible: Vec<TypedIngredient>,
    pub under_list: Option<TypedIngredient>,
    pub under_bookmarks: Option<TypedIngredient>,
    pub under_recipes: Option<TypedIngredient>,
}

#[derive(Default)]
struct State {
    text: String,
    found: Arc<[TypedIngredient]>,
    seen: Seen,
    bookmarks: Vec<Arc<Bookmark>>,
    asks: Vec<Ask>,
}

/// JEI's lists as other mods see them, as they were in the last frame. What a mod changes here can be
/// read back at once; the lists follow in the next frame.
#[derive(Default)]
pub struct Overlay {
    wanted: AtomicBool,
    state: Mutex<State>,
    hidden: Mutex<HideList>,
}


impl Overlay {
    /// Someone asks. Until then JEI doesn't write down what is on the screen.
    pub(crate) fn want(&self) -> &Self {
        self.wanted.store(true, Ordering::Relaxed);
        self
    }
    pub(crate) fn is_wanted(&self) -> bool {
        self.wanted.load(Ordering::Relaxed)
    }
    pub(crate) fn set_hidden(&self, list: HideList) {
        *self.hidden.lock().unwrap_or_else(PoisonError::into_inner) = list;
    }
    pub(crate) fn take_asks(&self) -> Vec<Ask> {
        std::mem::take(&mut self.state.lock().unwrap_or_else(PoisonError::into_inner).asks)
    }
    /// What there is now. While a mod's wishes wait, those count.
    pub(crate) fn set_lists(&self, text: &str, found: Arc<[TypedIngredient]>, bookmarks: &[Arc<Bookmark>]) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if !state.asks.is_empty() {
            return;
        }
        if state.text != text {
            text.clone_into(&mut state.text);
        }
        state.found = found;
        if state.bookmarks.len() != bookmarks.len() || state.bookmarks.iter().zip(bookmarks).any(|(a, b)| !Arc::ptr_eq(a, b)) {
            state.bookmarks = bookmarks.to_vec();
        }
    }
    pub(crate) fn set_seen(&self, seen: Seen) {
        self.state.lock().unwrap_or_else(PoisonError::into_inner).seen = seen;
    }

    // The search: `IIngredientFilter`.

    /// The words in the search box.
    pub fn filter_text(&self) -> String {
        self.state.lock().unwrap_or_else(PoisonError::into_inner).text.clone()
    }
    /// Searches for something.
    pub fn set_filter_text(&self, text: &str) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        text.clone_into(&mut state.text);
        state.asks.push(Ask::Search(text.to_owned()));
    }
    /// Everything that the search finds, in the order of the list. New words count from the next frame on.
    pub fn filtered(&self) -> Arc<[TypedIngredient]> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner).found.clone()
    }

    // The list of ingredients: `IIngredientListOverlay`.

    /// Whether the list is on the screen.
    pub fn is_list_shown(&self) -> bool {
        self.state.lock().unwrap_or_else(PoisonError::into_inner).seen.shown
    }
    /// Whether the player types in the search box.
    pub fn has_keyboard_focus(&self) -> bool {
        self.state.lock().unwrap_or_else(PoisonError::into_inner).seen.focused
    }
    /// The ingredients of the page that is open.
    pub fn visible(&self) -> Vec<TypedIngredient> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner).seen.visible.clone()
    }
    /// What the mouse is on in that list.
    pub fn under_mouse(&self) -> Option<TypedIngredient> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner).seen.under_list.clone()
    }
    /// What the mouse is on among the bookmarks: `IBookmarkOverlay`.
    pub fn bookmark_under_mouse(&self) -> Option<TypedIngredient> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner).seen.under_bookmarks.clone()
    }
    /// What the mouse is on in the window with recipes: `IRecipesGui.getIngredientUnderMouse`.
    pub fn recipe_ingredient_under_mouse(&self) -> Option<TypedIngredient> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner).seen.under_recipes.clone()
    }

    // The bookmarks: `IBookmarkManager`.

    fn add(&self, bookmark: Bookmark) -> bool {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if state.bookmarks.iter().any(|other| **other == bookmark) {
            return false;
        }
        let bookmark = Arc::new(bookmark);
        state.bookmarks.push(bookmark.clone());
        state.asks.push(Ask::Add(bookmark));
        true
    }
    fn remove(&self, is: impl Fn(&Bookmark) -> bool) -> bool {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(at) = state.bookmarks.iter().position(|other| is(other)) else { return false };
        let bookmark = state.bookmarks.remove(at);
        state.asks.push(Ask::Remove(bookmark));
        true
    }
    /// Whether an ingredient is bookmarked.
    pub fn is_bookmarked(&self, cx: &Context, ingredient: &TypedIngredient) -> bool {
        let bookmark = Bookmark::of(cx, ingredient);
        self.state.lock().unwrap_or_else(PoisonError::into_inner).bookmarks.iter().any(|other| **other == bookmark)
    }
    /// Bookmarks an ingredient. False when it was already.
    pub fn add_bookmark(&self, cx: &Context, ingredient: &TypedIngredient) -> bool {
        self.add(Bookmark::of(cx, ingredient))
    }
    /// Takes its bookmark away. False when there was none.
    pub fn remove_bookmark(&self, cx: &Context, ingredient: &TypedIngredient) -> bool {
        let bookmark = Bookmark::of(cx, ingredient);
        self.remove(|other| *other == bookmark)
    }
    /// Whether a recipe is bookmarked.
    pub fn is_recipe_bookmarked(&self, cx: &Context, page: &Identifier, recipe: &AnyRecipe) -> bool {
        let bookmarks = self.state.lock().unwrap_or_else(PoisonError::into_inner).bookmarks.clone();
        bookmarks.iter().any(|other| other.is_recipe(cx, page, recipe))
    }
    /// Bookmarks a recipe. False when it was already, or when it has no name or nothing to show.
    pub fn add_recipe_bookmark(&self, cx: &Context, page: &Identifier, recipe: &AnyRecipe) -> bool {
        !self.is_recipe_bookmarked(cx, page, recipe)
            && cx.jei.recipes().category(page).is_some()
            && cx.jei.recipes().layout(cx, page, recipe, &FocusGroup::EMPTY).and_then(|layout| Bookmark::of_layout(cx, &layout)).is_some_and(|bookmark| self.add(bookmark))
    }
    /// Takes the bookmark of a recipe away. False when there was none.
    pub fn remove_recipe_bookmark(&self, cx: &Context, page: &Identifier, recipe: &AnyRecipe) -> bool {
        self.remove(|other| other.is_recipe(cx, page, recipe))
    }

    // What the player hid: `IEditModeConfig`.

    /// How an ingredient is hidden, if it is.
    pub fn hidden_modes(&self, cx: &Context, ingredient: &TypedIngredient) -> Vec<HideMode> {
        let modes = self.hidden.lock().unwrap_or_else(PoisonError::into_inner).modes(cx, ingredient);
        [HideMode::Single, HideMode::Wildcard].into_iter().zip(modes).filter_map(|(mode, on)| on.then_some(mode)).collect()
    }
    /// Hides an ingredient, as the player can in edit mode.
    pub fn hide(&self, cx: &Context, ingredient: &TypedIngredient, mode: HideMode) {
        if self.hidden.lock().unwrap_or_else(PoisonError::into_inner).hide(cx, &Shared(cx.host), ingredient, mode) {
            self.state.lock().unwrap_or_else(PoisonError::into_inner).asks.push(Ask::HidingChanged);
        }
    }
    /// Shows it again.
    pub fn show(&self, cx: &Context, ingredient: &TypedIngredient, mode: HideMode) {
        if self.hidden.lock().unwrap_or_else(PoisonError::into_inner).show(cx, &Shared(cx.host), ingredient, mode) {
            self.state.lock().unwrap_or_else(PoisonError::into_inner).asks.push(Ask::HidingChanged);
        }
    }
}

/// `IJeiKeyMappings`: JEI's keys that other mods may use for their own lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JeiKey {
    /// Shows how it is made.
    ShowRecipe,
    /// Shows what it is used for.
    ShowUses,
    /// Bookmarks it.
    Bookmark,
}

impl JeiKey {
    fn keys(self) -> &'static [input::Key] {
        match self {
            Self::ShowRecipe => &[input::Key::ShowRecipe, input::Key::ShowRecipe2],
            Self::ShowUses => &[input::Key::ShowUses, input::Key::ShowUses2],
            Self::Bookmark => &[input::Key::Bookmark],
        }
    }
    /// `isActiveAndMatches`: whether this key, such as `key.keyboard.r`, with what is held, is it.
    pub fn matches(self, host: &dyn ClientHost, key: &str, modifiers: ClientModifiers) -> bool {
        let pressed = input::Input { mouse: [0.0; 2], pressed: input::Pressed::Key(key.to_owned()), modifiers };
        pressed.is_any(host, self.keys())
    }
    /// The same for a mouse button: 0 left, 1 right, 2 middle.
    pub fn matches_mouse(self, host: &dyn ClientHost, button: i32, modifiers: ClientModifiers) -> bool {
        input::Input { mouse: [0.0; 2], pressed: input::Pressed::Mouse(button), modifiers }.is_any(host, self.keys())
    }
    /// Whether the player gave it no key.
    pub fn is_unbound(self, host: &dyn ClientHost) -> bool {
        self.keys().iter().all(|key| key.is_unbound(host))
    }
    /// What the player calls it.
    pub fn name(self, host: &dyn ClientHost) -> Text {
        let keys = self.keys();
        keys.iter().find(|key| !key.is_unbound(host)).unwrap_or(&keys[0]).name(host)
    }
}
