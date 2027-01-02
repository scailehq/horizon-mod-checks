//! What JEI can show: a stack of items, an amount of a fluid, or anything another mod teaches it.
//!
//! JEI's `IIngredientType`, `ITypedIngredient`, `IIngredientHelper` and `IIngredientRenderer`.
pub use crate::ingredients::{FluidRenderer, IngredientChange, IngredientListener, TilingDirection};
use super::{TagKey, TooltipBuilder, Uid, UidContext};
use mod_api::ClientHost;
use mod_api::{Components, DrawContext, FluidKey, FluidStack, Identifier, ItemKey, ItemStack, Text};
use std::any::Any;
use std::fmt;
use std::sync::Arc;

/// A kind of thing JEI shows, by name: `item_stack`, `fluid_stack`, or another mod's own.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct IngredientType(Arc<str>);

impl IngredientType {
    /// `VanillaTypes.ITEM_STACK`.
    pub fn item() -> Self {
        Self::new("item_stack")
    }
    /// `NeoForgeTypes.FLUID_STACK`.
    pub fn fluid() -> Self {
        Self::new("fluid_stack")
    }
    /// Another mod's own kind. Use a name with your mod's id in it, such as `mymod:gas`.
    pub fn new(uid: &str) -> Self {
        Self(uid.into())
    }
    /// Its name, as JEI writes it in the bookmarks file.
    pub fn uid(&self) -> &str {
        &self.0
    }
    /// How the file with the order of kinds names it: by its class in Java. Another mod's kind has only its name.
    pub(crate) fn java_class(&self) -> &str {
        match &*self.0 {
            "item_stack" => "net.minecraft.world.item.ItemStack",
            "fluid_stack" => "net.neoforged.neoforge.fluids.FluidStack",
            other => other,
        }
    }
}

/// Another mod's own kind of ingredient.
#[derive(Clone)]
pub struct CustomIngredient {
    ty: IngredientType,
    value: Arc<dyn Any + Send + Sync>,
}

impl CustomIngredient {
    /// `value` as an ingredient of kind `ty`. JEI hands it back to that kind's helper and renderer.
    pub fn new<T: Any + Send + Sync>(ty: IngredientType, value: T) -> Self {
        Self { ty, value: Arc::new(value) }
    }
    /// The value, when it is a `T`.
    pub fn get<T: Any>(&self) -> Option<&T> {
        self.value.downcast_ref()
    }
}

/// `ITypedIngredient`: one ingredient, whatever its kind.
#[derive(Clone)]
pub enum TypedIngredient {
    /// A stack of items.
    Item(ItemStack),
    /// An amount of a fluid.
    Fluid(FluidStack),
    /// Something of another mod.
    Custom(CustomIngredient),
}

impl fmt::Debug for TypedIngredient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Item(stack) => write!(f, "{stack:?}"),
            Self::Fluid(stack) => write!(f, "{stack:?}"),
            Self::Custom(custom) => write!(f, "{}", custom.ty.uid()),
        }
    }
}

impl From<ItemStack> for TypedIngredient {
    fn from(stack: ItemStack) -> Self {
        Self::Item(stack)
    }
}
impl From<ItemKey> for TypedIngredient {
    fn from(item: ItemKey) -> Self {
        Self::Item(ItemStack::of(item))
    }
}
impl From<FluidStack> for TypedIngredient {
    fn from(stack: FluidStack) -> Self {
        Self::Fluid(stack)
    }
}
impl From<CustomIngredient> for TypedIngredient {
    fn from(custom: CustomIngredient) -> Self {
        Self::Custom(custom)
    }
}

impl TypedIngredient {
    /// Whether it is the same thing with the same amount and the same components.
    pub(crate) fn is(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Item(a), Self::Item(b)) => a == b,
            (Self::Fluid(a), Self::Fluid(b)) => a == b,
            (Self::Custom(a), Self::Custom(b)) => a.ty == b.ty && Arc::ptr_eq(&a.value, &b.value),
            _ => false,
        }
    }
    /// Its kind.
    pub fn ty(&self) -> IngredientType {
        match self {
            Self::Item(_) => IngredientType::item(),
            Self::Fluid(_) => IngredientType::fluid(),
            Self::Custom(custom) => custom.ty.clone(),
        }
    }
    /// The stack, when it is one of items.
    pub fn item(&self) -> Option<&ItemStack> {
        if let Self::Item(stack) = self { Some(stack) } else { None }
    }
    /// The fluid, when it is one.
    pub fn fluid(&self) -> Option<&FluidStack> {
        if let Self::Fluid(stack) = self { Some(stack) } else { None }
    }
    /// The other mod's value, when it is a `T`.
    pub fn custom<T: Any>(&self) -> Option<&T> {
        if let Self::Custom(custom) = self { custom.get() } else { None }
    }
    /// What it is without its extra data: an item or a fluid. None for another mod's kind.
    pub fn base(&self) -> Option<Uid> {
        match self {
            Self::Item(stack) => Some(Uid::Item(stack.item())),
            Self::Fluid(stack) => stack.key().map(Uid::Fluid),
            Self::Custom(_) => None,
        }
    }
}

/// `IIngredientHelper`: what JEI asks about a kind of ingredient. Only ever called with its own kind.
pub trait IngredientHelper: Send + Sync {
    /// The kind it is about.
    fn ingredient_type(&self) -> IngredientType;
    /// The name JEI shows, sorts and searches by.
    fn display_name(&self, host: &dyn ClientHost, ingredient: &TypedIngredient) -> String;
    /// What makes it the same as another. The amount never counts.
    fn uid(&self, host: &dyn ClientHost, ingredient: &TypedIngredient, context: UidContext) -> Uid;
    /// What it is without its subtype, so that every potion belongs together.
    fn grouping_uid(&self, host: &dyn ClientHost, ingredient: &TypedIngredient) -> Uid {
        self.uid(host, ingredient, UidContext::Ingredient)
    }
    /// Whether there are several versions of it, such as the potions.
    fn has_subtypes(&self, _ingredient: &TypedIngredient) -> bool {
        false
    }
    /// The mod whose name is shown with it.
    fn display_mod_id(&self, host: &dyn ClientHost, ingredient: &TypedIngredient) -> String {
        self.identifier(host, ingredient).namespace().to_owned()
    }
    /// How much of it there is, or -1 when it has no amount.
    fn amount(&self, _ingredient: &TypedIngredient) -> i64 {
        -1
    }
    /// The same with another amount.
    fn copy_with_amount(&self, ingredient: &TypedIngredient, _amount: i64) -> TypedIngredient {
        ingredient.clone()
    }
    /// Its main colours, for searching with `^`.
    fn colors(&self, _host: &dyn ClientHost, _ingredient: &TypedIngredient) -> Vec<u32> {
        Vec::new()
    }
    /// Its id in the registry.
    fn identifier(&self, host: &dyn ClientHost, ingredient: &TypedIngredient) -> Identifier;
    /// What cheat mode gives for it. None gives nothing.
    fn cheat_stack(&self, _host: &dyn ClientHost, _ingredient: &TypedIngredient) -> Option<ItemStack> {
        None
    }
    /// The same with the usual amount: one item, a bucket of a fluid.
    fn normalize(&self, ingredient: &TypedIngredient) -> TypedIngredient {
        ingredient.clone()
    }
    /// Whether it can be shown at all.
    fn is_valid(&self, _host: &dyn ClientHost, _ingredient: &TypedIngredient) -> bool {
        true
    }
    /// Whether the server knows it.
    fn is_on_server(&self, _host: &dyn ClientHost, _ingredient: &TypedIngredient) -> bool {
        true
    }
    /// The tags it is in, for searching with `#`.
    fn tags(&self, _host: &dyn ClientHost, _ingredient: &TypedIngredient) -> Vec<Identifier> {
        Vec::new()
    }
    /// Whether a tag says that recipe viewers hide it (`c:hidden_from_recipe_viewers`).
    fn is_hidden_by_tags(&self, host: &dyn ClientHost, ingredient: &TypedIngredient) -> bool {
        self.tags(host, ingredient).iter().any(|tag| tag.to_string() == super::HIDDEN_FROM_RECIPE_VIEWERS)
    }
    /// A line for the log when something is wrong with it.
    fn error_info(&self, host: &dyn ClientHost, ingredient: &TypedIngredient) -> String {
        self.identifier(host, ingredient).to_string()
    }
    /// The tag that has exactly these in it, when there is one.
    fn tag_equivalent(&self, _host: &dyn ClientHost, _ingredients: &[&TypedIngredient]) -> Option<TagKey> {
        None
    }
    /// How it is written in the bookmarks file. None when it can't be bookmarked over a restart.
    fn to_json(&self, _host: &dyn ClientHost, _ingredient: &TypedIngredient) -> Option<mod_api::serde_json::Value> {
        None
    }
    /// Reads back what [`to_json`](Self::to_json) wrote.
    fn from_json(&self, _host: &dyn ClientHost, _value: &mod_api::serde_json::Value) -> Option<TypedIngredient> {
        None
    }
}

/// `IIngredientRenderContext`: what an ingredient is drawn for.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum RenderContext {
    /// In a list or a recipe.
    #[default]
    Ingredient,
    /// On a tab or as another small picture.
    Icon,
}

/// `IIngredientRenderer`: how a kind of ingredient is drawn. Only ever called with its own kind.
pub trait IngredientRenderer: Send + Sync {
    /// Draws it with its top left corner at `x`, `y`.
    fn draw(&self, host: &dyn ClientHost, draw: &mut dyn DrawContext, ingredient: &TypedIngredient, x: f32, y: f32, context: RenderContext);
    /// The lines shown when the mouse is on it.
    fn tooltip(&self, host: &dyn ClientHost, tooltip: &mut TooltipBuilder, ingredient: &TypedIngredient, advanced: bool);
    /// How wide it is drawn.
    fn width(&self) -> i32 {
        16
    }
    /// How high it is drawn.
    fn height(&self) -> i32 {
        16
    }
}

/// `IIngredientDecorator`: draws something on top of an ingredient in the list and in recipes. Hand it over
/// with `cx.jei.ingredients().add_decorator` in `register_gui_handlers`.
pub trait IngredientDecorator: Send + Sync {
    /// Draws over the ingredient at `x`, `y`. Not asked for small pictures, such as a page's own.
    fn draw(&self, host: &dyn ClientHost, draw: &mut dyn DrawContext, ingredient: &TypedIngredient, x: f32, y: f32);
}

/// A fluid stack of `amount` millibuckets with components, as `IPlatformFluidHelper.create`.
pub fn fluid_stack(fluid: FluidKey, amount: u32, components: Option<Components>) -> FluidStack {
    let mut stack = FluidStack::new(fluid, amount);
    stack.components = components.filter(|patch| !patch.as_nbt().is_empty()).map(Box::new);
    stack
}

/// The text's own characters in the player's language (`Component.getString`).
pub fn string_of(host: &dyn ClientHost, text: &Text) -> String {
    host.text_string(text).unwrap_or_else(|_| text.plain())
}
