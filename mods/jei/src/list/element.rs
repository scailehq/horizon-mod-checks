//! What stands on a place of a list: `IElement`, and what the player bookmarked: `IBookmark`.
use crate::api::{AnyRecipe, TagKey, TypedIngredient};
use mod_api::Identifier;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// What a bookmark keeps.
#[derive(Clone)]
pub enum Kept {
    /// An ingredient, with its text in the file. `IngredientBookmark`.
    Ingredient(String),
    /// `RecipeBookmark`.
    Recipe {
        /// The page it is on.
        page: Identifier,
        /// The recipe.
        recipe: AnyRecipe,
        /// Its id.
        id: Identifier,
        /// Whether what is shown is what it makes, and not something it needs.
        shows_output: bool,
    },
}

impl std::fmt::Display for Kept {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Ingredient(name) => f.write_str(name),
            Self::Recipe { page, id, .. } => write!(f, "{page} {id}"),
        }
    }
}

/// Something the player bookmarked.
pub struct Bookmark {
    /// What is shown for it.
    pub ingredient: TypedIngredient,
    /// What it is.
    pub kept: Kept,
    dragged: AtomicBool,
}

impl Bookmark {
    /// A bookmark that is in sight.
    pub fn new(ingredient: TypedIngredient, kept: Kept) -> Self {
        Self { ingredient, kept, dragged: AtomicBool::new(false) }
    }
    /// `isVisible`: false while the player drags it.
    pub fn is_visible(&self) -> bool {
        !self.dragged.load(Ordering::Relaxed)
    }
    /// `setVisible`.
    pub fn set_visible(&self, visible: bool) {
        self.dragged.store(!visible, Ordering::Relaxed);
    }
    /// The recipe, for one that is a recipe.
    pub fn recipe(&self) -> Option<(&Identifier, &AnyRecipe, &Identifier)> {
        match &self.kept {
            Kept::Recipe { page, recipe, id, .. } => Some((page, recipe, id)),
            Kept::Ingredient(_) => None,
        }
    }
}

impl PartialEq for Bookmark {
    fn eq(&self, other: &Self) -> bool {
        match (&self.kept, &other.kept) {
            (Kept::Ingredient(a), Kept::Ingredient(b)) => match (&self.ingredient, &other.ingredient) {
                (TypedIngredient::Item(a), TypedIngredient::Item(b)) => a == b,
                (x, y) => a == b && x.ty() == y.ty(),
            },
            (Kept::Recipe { page, id, .. }, Kept::Recipe { page: other_page, id: other_id, .. }) => page == other_page && id == other_id,
            _ => false,
        }
    }
}

/// More about an element than its ingredient.
#[derive(Clone)]
pub enum ElementKind {
    /// Nothing more.
    Plain,
    /// It is a bookmark.
    Bookmark(Arc<Bookmark>),
    /// A slot shows it for a whole tag.
    Tag(TagKey),
}

/// `IElement`.
#[derive(Clone)]
pub struct Element {
    /// What is drawn and looked up.
    pub ingredient: TypedIngredient,
    /// What else it is.
    pub kind: ElementKind,
}

impl Element {
    /// `IngredientElement`.
    pub fn plain(ingredient: TypedIngredient) -> Self {
        Self { ingredient, kind: ElementKind::Plain }
    }
    /// `IngredientBookmarkElement` or `RecipeBookmarkElement`.
    pub fn bookmarked(bookmark: Arc<Bookmark>) -> Self {
        Self { ingredient: bookmark.ingredient.clone(), kind: ElementKind::Bookmark(bookmark) }
    }
    /// Its bookmark.
    pub fn bookmark(&self) -> Option<&Arc<Bookmark>> {
        if let ElementKind::Bookmark(bookmark) = &self.kind { Some(bookmark) } else { None }
    }
    /// `isVisible`.
    pub fn is_visible(&self) -> bool {
        self.bookmark().is_none_or(|bookmark| bookmark.is_visible())
    }
    /// Whether this is the very same element, not one that looks like it.
    pub fn is(&self, other: &Self) -> bool {
        match (&self.kind, &other.kind) {
            (ElementKind::Bookmark(a), ElementKind::Bookmark(b)) => Arc::ptr_eq(a, b),
            (ElementKind::Bookmark(_), _) | (_, ElementKind::Bookmark(_)) => false,
            _ => self.ingredient.is(&other.ingredient),
        }
    }
}
