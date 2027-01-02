//! Moving the ingredients of a recipe into the window the player has open: `mezz.jei.api.recipe.transfer`.
use super::*;
use crate::gui::colors::{self, GuiColor};
use crate::transfer::{self, Request};
use mod_api::{DrawContext, ItemStack, MenuRef, MenuSlotKind, Text};
use std::ops::Range;

/// Which window it is: the class and the `MenuType` of a container.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum MenuKind {
    /// The player's own inventory, which has no type.
    Inventory,
    /// Any other, by the name of its type: `minecraft:crafting`.
    Type(Identifier),
}

impl MenuKind {
    /// A type by its name.
    ///
    /// # Panics
    /// When it is no proper name.
    pub fn of(id: &str) -> Self {
        Self::Type(Identifier::parse(id).expect("the name of a menu type"))
    }
}

/// A slot of an open window.
#[derive(Clone, Debug, Default)]
pub struct MenuSlot {
    /// What is in it.
    pub stack: Option<ItemStack>,
    /// `Slot.allowModification`: whether the player may take that out and put it back.
    pub changeable: bool,
    /// `Slot.isFake`: it only shows what would be made.
    pub result: bool,
}

/// The window the player has open, as it is now.
#[derive(Clone, Debug)]
pub struct Menu {
    /// Which window it is.
    pub kind: MenuKind,
    /// The game's own. None only in a test.
    pub handle: Option<MenuRef>,
    /// Its slots, in the order of the window.
    pub slots: Vec<MenuSlot>,
}

impl Menu {
    /// Looks at one. None when it is closed.
    pub fn read(host: &dyn ClientHost, handle: MenuRef) -> Option<Self> {
        let kind = match handle.kind(host)? {
            Some(id) => MenuKind::Type(Identifier::parse(&id).ok()?),
            None => MenuKind::Inventory,
        };
        let kinds = handle.slot_kinds(host).unwrap_or_default();
        let slots = (0..handle.slot_count(host)?)
            .map(|at| {
                let stack = handle.slot(host, at).flatten();
                let gives = handle.slot_gives(host, at) == Some(true);
                let changeable = gives && stack.as_ref().is_none_or(|stack| handle.slot_holds(host, at, stack).is_some_and(|holds| holds > 0));
                MenuSlot { stack, changeable, result: matches!(kinds.get(at), Some(MenuSlotKind::Result)) }
            })
            .collect();
        Some(Self { kind, handle: Some(handle), slots })
    }
}

/// `IRecipeSlotView`: a slot of the recipe, as a [`TransferHandler`] sees it.
#[derive(Clone)]
pub struct SlotView<'a> {
    slot: &'a RecipeSlot,
    instead: Option<Vec<TypedIngredient>>,
}

impl<'a> SlotView<'a> {
    pub(crate) fn new(slot: &'a RecipeSlot) -> Self {
        Self { slot, instead: None }
    }
    /// The slot itself.
    pub fn slot(&self) -> &'a RecipeSlot {
        self.slot
    }
    /// `getAllIngredients`.
    pub fn all(&self, cx: &Context) -> Vec<TypedIngredient> {
        self.instead.clone().unwrap_or_else(|| self.slot.all(cx))
    }
    /// Whether it needs nothing.
    pub fn is_empty(&self) -> bool {
        self.instead.as_ref().map_or_else(|| self.slot.is_empty(), Vec::is_empty)
    }
    /// `getDisplayedIngredient`.
    pub fn displayed(&self, cx: &Context) -> Option<TypedIngredient> {
        match &self.instead {
            Some(instead) => instead.first().cloned(),
            None => self.slot.displayed(cx),
        }
    }
    /// `copyWithIngredients`: the same slot, that asks for other items.
    #[must_use]
    pub fn with_items(&self, items: impl IntoIterator<Item = ItemStack>) -> Self {
        Self { slot: self.slot, instead: Some(items.into_iter().map(TypedIngredient::from).collect()) }
    }
}

/// `IRecipeTransferContext`: the recipe to move, and where to.
#[derive(Clone)]
pub struct Transfer<'a> {
    /// Its number, for the server's answer.
    pub id: i32,
    /// The recipe.
    pub recipe: &'a AnyRecipe,
    /// The name of its page.
    pub recipe_type: Identifier,
    /// The open window.
    pub menu: &'a Menu,
    /// The slots of the recipe.
    pub slots: Vec<SlotView<'a>>,
    /// As many as fit, instead of one.
    pub max: bool,
}

impl<'a> Transfer<'a> {
    /// The recipe, when it is a `T`.
    pub fn recipe<T: 'static>(&self) -> Option<&'a T> {
        self.recipe.downcast_ref()
    }
    /// The slots with this role.
    pub fn slots_of(&self, role: Role) -> Vec<SlotView<'a>> {
        self.slots.iter().filter(|view| view.slot.role() == role).cloned().collect()
    }
    /// `copyWithRecipeSlots`: the same with other slots.
    #[must_use]
    pub fn with_slots(&self, slots: Vec<SlotView<'a>>) -> Self {
        Self { slots, ..self.clone() }
    }
}

/// `IRecipeTransferError.Type`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TransferErrorType {
    /// Something is wrong with the mod or JEI: the button stays away.
    Internal,
    /// The player can do something about it: the button is off and says why.
    UserFacing,
    /// The recipe can be moved, but something is to be said.
    Cosmetic,
}

impl TransferErrorType {
    /// Whether the recipe can be moved all the same.
    pub fn allows_transfer(self) -> bool {
        self == Self::Cosmetic
    }
}

/// `IRecipeTransferError`: why a recipe can't be moved.
#[allow(unused_variables)]
pub trait TransferError: Send + Sync {
    /// How bad it is.
    fn kind(&self) -> TransferErrorType;
    /// The colour over the button, for one that allows the transfer.
    fn button_highlight(&self) -> u32 {
        0x80FF_A500
    }
    /// Draws on the recipe while the mouse is on the button. `slots` are those of the recipe,
    /// and 0, 0 is its left top corner.
    fn show(&self, cx: &Context, draw: &mut dyn DrawContext, mouse: [f64; 2], slots: &[RecipeSlot]) {}
    /// The words for the button.
    fn tooltip(&self, cx: &Context, tooltip: &mut TooltipBuilder) {}
    /// How many ingredients are missing, if known: recipes with fewer come first.
    fn missing_count(&self) -> Option<usize> {
        None
    }
}

/// What a [`TransferHandler`] answers. An error may still allow the transfer.
pub type TransferResult = Result<(), Box<dyn TransferError>>;

struct Internal;
impl TransferError for Internal {
    fn kind(&self) -> TransferErrorType {
        TransferErrorType::Internal
    }
}

struct Message {
    text: Text,
    /// The numbers of the slots for which something is missing.
    missing: Vec<usize>,
}
impl TransferError for Message {
    fn kind(&self) -> TransferErrorType {
        TransferErrorType::UserFacing
    }
    fn show(&self, _: &Context, draw: &mut dyn DrawContext, _: [f64; 2], slots: &[RecipeSlot]) {
        for slot in slots.iter().filter(|slot| self.missing.contains(&slot.index)) {
            slot.draw_highlight(draw, colors::get(GuiColor::TransferMissing));
        }
    }
    fn tooltip(&self, _: &Context, tooltip: &mut TooltipBuilder) {
        tooltip.add(Text::translate("jei.tooltip.transfer", vec![]));
        tooltip.add(colored(self.text.clone(), "red"));
    }
    fn missing_count(&self) -> Option<usize> {
        (!self.missing.is_empty()).then_some(self.missing.len())
    }
}

/// `createInternalError`: the recipe can't be moved, and the player can't help it.
pub fn internal_error() -> Box<dyn TransferError> {
    Box::new(Internal)
}
/// `createUserErrorWithTooltip`: says why the recipe can't be moved.
pub fn user_error(text: Text) -> Box<dyn TransferError> {
    Box::new(Message { text, missing: Vec::new() })
}
/// `createUserErrorForMissingSlots`: says why, and marks the slots.
pub fn missing_error<'a>(text: Text, missing: impl IntoIterator<Item = &'a SlotView<'a>>) -> Box<dyn TransferError> {
    Box::new(Message { text, missing: missing.into_iter().map(|view| view.slot.index).collect() })
}

/// `IRecipeTransferHandler`, and `IUniversalRecipeTransferHandler`: moves recipes into a window.
/// Most windows need only a [`TransferInfo`].
pub trait TransferHandler: Send + Sync {
    /// The window it is for.
    fn menu(&self) -> MenuKind;
    /// Says whether this recipe can be moved, and moves it if `act`. A handler that sends a message
    /// of its own calls [`Transfers::complete`] when its answer is there.
    fn transfer(&self, cx: &Context, transfer: &Transfer, act: bool) -> TransferResult;
}

/// `IRecipeTransferInfo`: where the slots of a window are.
#[allow(unused_variables)]
pub trait TransferInfo: Send + Sync {
    /// The window it is for.
    fn menu(&self) -> MenuKind;
    /// The name of the page it is for.
    fn recipe_type(&self) -> Identifier;
    /// Whether this recipe fits in this window. If not, an error can say why.
    fn can_handle(&self, cx: &Context, transfer: &Transfer) -> Result<(), Option<Box<dyn TransferError>>> {
        Ok(())
    }
    /// The numbers of the slots where the ingredients go, in the order of the recipe's inputs.
    fn recipe_slots(&self, cx: &Context, transfer: &Transfer) -> Vec<u32>;
    /// The numbers of the slots where they may come from.
    fn inventory_slots(&self, cx: &Context, transfer: &Transfer) -> Vec<u32>;
    /// With as many as fit: whether every slot gets as much as the others.
    fn complete_sets(&self, cx: &Context, transfer: &Transfer) -> bool {
        true
    }
}

/// `createBasicRecipeTransferInfo`: slots that follow each other.
pub struct BasicTransfer {
    /// The window.
    pub menu: MenuKind,
    /// The name of the page.
    pub recipe_type: Identifier,
    /// The slots of the recipe.
    pub recipe: Range<u32>,
    /// The slots of the player.
    pub inventory: Range<u32>,
}

impl TransferInfo for BasicTransfer {
    fn menu(&self) -> MenuKind {
        self.menu.clone()
    }
    fn recipe_type(&self) -> Identifier {
        self.recipe_type.clone()
    }
    fn recipe_slots(&self, _: &Context, _: &Transfer) -> Vec<u32> {
        self.recipe.clone().collect()
    }
    fn inventory_slots(&self, _: &Context, _: &Transfer) -> Vec<u32> {
        self.inventory.clone().collect()
    }
}

/// `createUnregisteredRecipeTransferHandler`: the handler that JEI makes of a [`TransferInfo`], for
/// a handler that only adds something to it.
pub struct InfoHandler<I>(pub I);

impl<I: TransferInfo> InfoHandler<I> {
    /// What it would ask of the server.
    pub fn plan(&self, cx: &Context, transfer: &Transfer) -> Result<Request, Box<dyn TransferError>> {
        transfer::plan(cx, &self.0, transfer)
    }
}

impl<I: TransferInfo> TransferHandler for InfoHandler<I> {
    fn menu(&self) -> MenuKind {
        self.0.menu()
    }
    fn transfer(&self, cx: &Context, transfer: &Transfer, act: bool) -> TransferResult {
        if !has_server_support(cx) {
            return Err(no_server());
        }
        let request = self.plan(cx, transfer)?;
        if act {
            crate::net::transfer(cx.host, transfer.id, &request);
        }
        Ok(())
    }
}

/// `recipeTransferHasServerSupport`: whether the server has JEI too.
pub fn has_server_support(cx: &Context) -> bool {
    crate::net::jei_on_server(cx.host)
}
/// What to say when it hasn't.
pub(crate) fn no_server() -> Box<dyn TransferError> {
    user_error(Text::translate("jei.tooltip.error.recipe.transfer.no.server", vec![]))
}

/// `transferRecipeWithInputAlternatives`: the first of these that can be moved. If none can, why the
/// first can't.
pub fn transfer_alternatives(cx: &Context, handler: &dyn TransferHandler, transfer: &Transfer, alternatives: Vec<Vec<SlotView>>, act: bool) -> TransferResult {
    if alternatives.is_empty() {
        return handler.transfer(cx, transfer, act);
    }
    let mut first = Ok(());
    for slots in alternatives {
        let transfer = Transfer { slots, ..transfer.clone() };
        match handler.transfer(cx, &transfer, false) {
            Ok(()) => return if act { handler.transfer(cx, &transfer, true) } else { Ok(()) },
            Err(error) if first.is_ok() => first = Err(error),
            Err(_) => {}
        }
    }
    first
}

/// What a [`TransferListener`] hears about.
#[derive(Clone)]
pub struct TransferStarted {
    /// Its number.
    pub id: i32,
    /// The recipe.
    pub recipe: AnyRecipe,
    /// The name of its page.
    pub recipe_type: Identifier,
    /// The window it goes to.
    pub menu: MenuKind,
    /// As many as fit.
    pub max: bool,
}

/// `IRecipeTransferListener`.
#[allow(unused_variables)]
pub trait TransferListener: Send + Sync {
    /// The player pressed the button.
    fn before(&self, cx: &Context, transfer: &TransferStarted) {}
    /// The server answered: whether the ingredients were moved.
    fn after(&self, cx: &Context, transfer: &TransferStarted, moved: bool) {}
}
