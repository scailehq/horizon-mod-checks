//! What the player looked up: `IFocus` and `IFocusGroup`.
use super::{IngredientType, Role, TypedIngredient};

/// One ingredient the player looked up, and whether as something to make or to use.
#[derive(Clone, Debug)]
pub struct Focus {
    /// Made, used, or a place to craft.
    pub role: Role,
    /// The ingredient.
    pub value: TypedIngredient,
}

impl Focus {
    /// `IFocusFactory.createFocus`.
    pub fn new(role: Role, value: impl Into<TypedIngredient>) -> Self {
        Self { role, value: value.into() }
    }
}

/// Everything the player looked up at once. Mostly one, or none for a whole category.
#[derive(Clone, Debug, Default)]
pub struct FocusGroup(pub Vec<Focus>);

impl FocusGroup {
    /// Nothing looked up.
    pub const EMPTY: Self = Self(Vec::new());
    /// Whether nothing was looked up.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    /// All of them.
    pub fn all(&self) -> &[Focus] {
        &self.0
    }
    /// Those with a role.
    pub fn of(&self, role: Role) -> impl Iterator<Item = &Focus> {
        self.0.iter().filter(move |focus| focus.role == role)
    }
    /// Those of a kind of ingredient with a role.
    pub fn of_type<'a>(&'a self, ty: &'a IngredientType, role: Role) -> impl Iterator<Item = &'a Focus> {
        self.of(role).filter(move |focus| focus.value.ty() == *ty)
    }
    /// The items looked up with a role.
    pub fn items(&self, role: Role) -> impl Iterator<Item = &mod_api::ItemStack> {
        self.of(role).filter_map(|focus| focus.value.item())
    }
}

impl From<Vec<Focus>> for FocusGroup {
    fn from(focuses: Vec<Focus>) -> Self {
        Self(focuses)
    }
}
impl From<Focus> for FocusGroup {
    fn from(focus: Focus) -> Self {
        Self(vec![focus])
    }
}
