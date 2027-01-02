//! What a slot of a recipe stands for: Minecraft's `SlotDisplay`, and JEI's
//! `ISlotDisplayInterpreter`.
use super::{Context, TagKey, TypedIngredient};
use mod_api::{FluidKey, FluidStack, Identifier, ItemKey, ItemStack, Text};
use std::fmt;
use std::sync::Arc;

/// Works out ingredients when they are asked for.
pub type Compute = Arc<dyn Fn(&Context) -> Vec<TypedIngredient> + Send + Sync>;

/// What a slot stands for. JEI works out which ingredients that are, and keeps what it says about
/// them: which tag, whether every version of an item is good, and a line for the tooltip.
#[derive(Clone, Default)]
pub enum SlotDisplay {
    /// Nothing.
    #[default]
    Empty,
    /// Everything that burns.
    AnyFuel,
    /// An item, every version of it.
    Item(ItemKey),
    /// Exactly this stack.
    Stack(ItemStack),
    /// Every item in a tag of items, in every version.
    Tag(Identifier),
    /// Everything in a tag of fluids, this much of each.
    FluidTag(Identifier, u32),
    /// A bucket of a fluid.
    Fluid(FluidKey),
    /// Exactly this much of this fluid.
    FluidStack(FluidStack),
    /// Any ingredient, also another mod's own.
    Ingredient(TypedIngredient),
    /// Each of these, one after the other.
    Composite(Vec<SlotDisplay>),
    /// The first, which leaves the second behind.
    WithRemainder(Box<SlotDisplay>, Box<SlotDisplay>),
    /// These items with every potion.
    WithAnyPotion(Box<SlotDisplay>),
    /// Only those that have a component, by its id.
    OnlyWithComponent(Box<SlotDisplay>, String),
    /// These, and looking up any version of them finds the recipe.
    AllSubtypes(Box<SlotDisplay>),
    /// Worked out by the mod.
    Computed(Compute),
    /// Another one, with something said about it.
    Described(Box<SlotDisplay>, SlotDisplayInfo),
}

impl fmt::Debug for SlotDisplay {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => write!(f, "Empty"),
            Self::AnyFuel => write!(f, "AnyFuel"),
            Self::Item(item) => write!(f, "Item({item:?})"),
            Self::Stack(stack) => write!(f, "Stack({stack:?})"),
            Self::Tag(tag) => write!(f, "Tag(#{tag})"),
            Self::FluidTag(tag, amount) => write!(f, "FluidTag(#{tag}, {amount})"),
            Self::Fluid(fluid) => write!(f, "Fluid({fluid:?})"),
            Self::FluidStack(stack) => write!(f, "FluidStack({stack:?})"),
            Self::Ingredient(ingredient) => write!(f, "Ingredient({ingredient:?})"),
            Self::Composite(all) => f.debug_list().entries(all).finish(),
            Self::WithRemainder(input, _) => write!(f, "WithRemainder({input:?})"),
            Self::WithAnyPotion(child) => write!(f, "WithAnyPotion({child:?})"),
            Self::OnlyWithComponent(child, id) => write!(f, "OnlyWithComponent({child:?}, {id})"),
            Self::AllSubtypes(child) => write!(f, "AllSubtypes({child:?})"),
            Self::Computed(_) => write!(f, "Computed"),
            Self::Described(child, _) => write!(f, "Described({child:?})"),
        }
    }
}

impl SlotDisplay {
    /// Whether it is nothing at all.
    pub fn is_empty(&self) -> bool {
        matches!(self, Self::Empty)
    }
}

/// Something said about a display. Not said is something else than said to be nothing: what isn't
/// said is taken from what is inside.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum Said<T> {
    /// Nothing was said.
    #[default]
    Unsaid,
    /// There is none.
    Nothing,
    /// This.
    This(T),
}

impl<T: Clone> Said<T> {
    /// Its value, when there is one.
    pub fn get(&self) -> Option<&T> {
        if let Self::This(value) = self { Some(value) } else { None }
    }
    /// Whether anything was said.
    pub fn is_said(&self) -> bool {
        !matches!(self, Self::Unsaid)
    }
    fn or(&self, inner: &Self) -> Self {
        if self.is_said() { self.clone() } else { inner.clone() }
    }
}

/// `SlotDisplayInfo`: what is known about a slot's ingredients besides which they are.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct SlotDisplayInfo {
    /// Looking up any version of one of them finds the recipe, and all versions are shown.
    pub matches_all_subtypes: Said<bool>,
    /// The recipe takes any version, so where they are used up it counts as the one above.
    pub wildcard_for_subtypes: Said<bool>,
    /// The tag they come from.
    pub tag: Said<TagKey>,
    /// A line above the tooltip.
    pub tooltip_header: Said<Text>,
}

impl SlotDisplayInfo {
    /// Whether looking up any version finds the recipe.
    pub fn all_subtypes(&self) -> bool {
        self.matches_all_subtypes.get().copied().unwrap_or(false)
    }
    /// This, and what it doesn't say from `inner`.
    pub fn over(&self, inner: &Self) -> Self {
        Self {
            matches_all_subtypes: self.matches_all_subtypes.or(&inner.matches_all_subtypes),
            wildcard_for_subtypes: self.wildcard_for_subtypes.or(&inner.wildcard_for_subtypes),
            tag: self.tag.or(&inner.tag),
            tooltip_header: self.tooltip_header.or(&inner.tooltip_header),
        }
    }
}
