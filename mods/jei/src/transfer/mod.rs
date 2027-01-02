//! Moving a recipe into the open window. This side picks the slots; the server moves the items
//! (`fill.rs`).
pub(crate) mod container;
pub mod fill;
mod find;

use crate::api::*;
use crate::log;
pub use fill::Request;
use find::{Stock, Wanted};
use mod_api::{Identifier, ItemStack, Text};
use std::collections::HashMap;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

/// `TransferOperation`: so many from one slot to another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Operation {
    /// The slot it comes from.
    pub from: u32,
    /// The slot of the recipe it goes to.
    pub to: u32,
    /// How many, for one recipe.
    pub count: u32,
}

/// `BasicRecipeTransferHandler`: what to ask of the server, or why it can't be done.
pub(crate) fn plan(cx: &Context, info: &dyn TransferInfo, transfer: &Transfer) -> Result<Request, Box<dyn TransferError>> {
    info.can_handle(cx, transfer).map_err(|error| error.unwrap_or_else(internal_error))?;
    let (crafting, inventory) = (info.recipe_slots(cx, transfer), info.inventory_slots(cx, transfer));
    let wrong = |what: String| {
        log::error(format_args!("The recipe transfer for {} doesn't work for the window {:?}: {what}", info.recipe_type(), transfer.menu.kind));
        internal_error()
    };
    let slots = &transfer.menu.slots;
    for &at in crafting.iter().chain(&inventory) {
        match slots.get(at as usize) {
            None => return Err(wrong(format!("it has no slot {at}"))),
            Some(slot) if slot.result => return Err(wrong(format!("slot {at} only shows what a recipe makes"))),
            Some(_) => {}
        }
    }
    let inputs = transfer.slots_of(Role::Input);
    if inputs.len() > crafting.len() {
        return Err(wrong(format!("the recipe has {} inputs and the window has {} places for them", inputs.len(), crafting.len())));
    }
    let mut stock = Vec::new();
    let mut has = |at: u32, stack: &ItemStack| stock.push(Stock { slot: at, uid: uid(cx, stack), count: stack.count() });
    let (mut filled, mut empty) = (0, 0);
    for &at in &crafting {
        let slot = &slots[at as usize];
        if let Some(stack) = &slot.stack {
            if !slot.changeable {
                return Err(wrong(format!("the player can't move what is in crafting slot {at}")));
            }
            filled += 1;
            has(at, stack);
        }
    }
    for &at in &inventory {
        let slot = &slots[at as usize];
        match &slot.stack {
            _ if !slot.changeable => {}
            Some(stack) => has(at, stack),
            None => empty += 1,
        }
    }
    let needed = inputs.iter().filter(|view| !view.is_empty()).count();
    if filled > needed + empty {
        return Err(user_error(Text::translate("jei.tooltip.error.recipe.transfer.inventory.full", vec![])));
    }
    let wanted: Vec<Wanted> = inputs.iter().map(|view| (!view.is_empty()).then(|| wants(cx, view))).collect();
    let operations = find::operations(&stock, &wanted, &crafting).map_err(|missing| {
        missing_error(Text::translate("jei.tooltip.error.recipe.transfer.missing", vec![]), missing.iter().map(|&at| &inputs[at]))
    })?;
    if let Some(shared) = crafting.iter().find(|at| inventory.contains(at)) {
        return Err(wrong(format!("slot {shared} is both an inventory and a crafting slot")));
    }
    Ok(Request { operations, crafting, inventory, max: transfer.max, complete_sets: info.complete_sets(cx, transfer) })
}

fn uid(cx: &Context, stack: &ItemStack) -> Uid {
    cx.jei.ingredients().uid(cx.host, &stack.clone().into(), UidContext::Recipe)
}

fn wants(cx: &Context, view: &SlotView) -> HashMap<Uid, u32> {
    let mut wants = HashMap::new();
    for stack in view.all(cx).iter().filter_map(TypedIngredient::item) {
        let count: &mut u32 = wants.entry(uid(cx, stack)).or_insert(1);
        *count = (*count).max(stack.count());
    }
    wants
}

/// Every [`TransferHandler`]: `IRecipeTransferManager`, with JEI's `RecipeTransferService`.
#[derive(Default)]
pub struct Transfers {
    handlers: HashMap<(MenuKind, Identifier), Arc<dyn TransferHandler>>,
    universal: HashMap<MenuKind, Arc<dyn TransferHandler>>,
    listeners: Vec<Box<dyn TransferListener>>,
    waiting: Mutex<HashMap<i32, TransferStarted>>,
}

static LAST: AtomicI32 = AtomicI32::new(0);

/// Whether the player is in spectator mode.
#[cfg(not(test))]
fn only_watches(cx: &Context) -> bool {
    cx.host.local_player().is_some_and(|player| player.is_spectator(cx.host) == Some(true))
}
#[cfg(test)]
fn only_watches(_: &Context) -> bool {
    WATCHES.get()
}
#[cfg(test)]
thread_local!(static WATCHES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });

impl Transfers {
    /// `addRecipeTransferHandler`. The last one for a window and a page counts.
    pub fn add(&mut self, handler: impl TransferHandler + 'static, recipe_type: Identifier) {
        self.handlers.insert((handler.menu(), recipe_type), Arc::new(handler));
    }
    /// `addRecipeTransferHandler` for a window that only needs its slots named.
    pub fn add_info(&mut self, info: impl TransferInfo + 'static) {
        let recipe_type = info.recipe_type();
        self.add(InfoHandler(info), recipe_type);
    }
    /// `addUniversalRecipeTransferHandler`: for every page without a handler of its own.
    pub fn add_universal(&mut self, handler: impl TransferHandler + 'static) {
        self.universal.insert(handler.menu(), Arc::new(handler));
    }
    /// `addRecipeTransferListener`.
    pub fn add_listener(&mut self, listener: impl TransferListener + 'static) {
        self.listeners.push(Box::new(listener));
    }
    /// `getRecipeTransferHandler`.
    pub fn handler(&self, menu: &MenuKind, recipe_type: &Identifier) -> Option<&Arc<dyn TransferHandler>> {
        self.handlers.get(&(menu.clone(), recipe_type.clone())).or_else(|| self.universal.get(menu))
    }
    /// `getTransferRecipeError`: whether the recipe can be moved now.
    pub fn check(&self, cx: &Context, menu: &Menu, layout: &RecipeLayout) -> TransferResult {
        self.run(cx, menu, layout, false, false)
    }
    /// `transferRecipe`: moves it. False when it can't be.
    pub fn transfer(&self, cx: &Context, menu: &Menu, layout: &RecipeLayout, max: bool) -> bool {
        self.run(cx, menu, layout, max, true).map_or_else(|error| error.kind().allows_transfer(), |()| true)
    }
    fn run(&self, cx: &Context, menu: &Menu, layout: &RecipeLayout, max: bool, act: bool) -> TransferResult {
        let recipe_type = layout.category().uid();
        let Some(handler) = self.handler(&menu.kind, &recipe_type) else {
            if act {
                log::error(format_args!("No Recipe Transfer handler for container {:?}", menu.kind));
            }
            return Err(internal_error());
        };
        // Whoever only watches moves nothing (B84). The original forgets to ask.
        if only_watches(cx) {
            return Err(user_error(Text::translate("gameMode.spectator", vec![])));
        }
        let id = LAST.try_update(Ordering::Relaxed, Ordering::Relaxed, |last| Some(last.checked_add(1).unwrap_or(1))).map_or(1, |last| last.checked_add(1).unwrap_or(1));
        let transfer = Transfer { id, recipe: layout.recipe(), recipe_type: recipe_type.clone(), menu, slots: layout.slots().iter().map(SlotView::new).collect(), max };
        if act {
            let started = TransferStarted { id, recipe: layout.recipe().clone(), recipe_type: recipe_type.clone(), menu: menu.kind.clone(), max };
            for listener in &self.listeners {
                log::guard(|| "Recipe transfer listener threw an error before recipe transfer".into(), || listener.before(cx, &started));
            }
            self.waiting().insert(id, started);
        }
        let result = log::guard(|| format!("Recipe transfer handler for container '{:?}' and recipe type '{recipe_type}' threw an error", menu.kind), || handler.transfer(cx, &transfer, act)).unwrap_or_else(|| Err(internal_error()));
        if act && result.as_ref().is_err_and(|error| !error.kind().allows_transfer()) {
            self.waiting().remove(&id);
        }
        result
    }
    fn waiting(&self) -> std::sync::MutexGuard<'_, HashMap<i32, TransferStarted>> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// `completeRecipeTransfer`: the answer to the transfer with this number is there.
    pub fn complete(&self, cx: &Context, id: i32, moved: bool) {
        let Some(started) = self.waiting().remove(&id) else { return };
        for listener in &self.listeners {
            log::guard(|| "Recipe transfer listener threw an error after recipe transfer".into(), || listener.after(cx, &started, moved));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;
    use mod_api::{Host, ItemKey};

    /// A page with as many slots as it is told, each for so many of an item. None: an empty one.
    struct Page;
    type Recipe = Vec<Option<(ItemKey, u32)>>;
    impl RecipeCategory for Page {
        type Recipe = Recipe;
        fn recipe_type(&self) -> RecipeType<Recipe> {
            RecipeType::new(Identifier::parse("test:page").unwrap())
        }
        fn title(&self) -> Text {
            Text::literal("Page")
        }
        fn width(&self) -> i32 {
            100
        }
        fn height(&self) -> i32 {
            20
        }
        fn icon(&self) -> Option<Picture> {
            None
        }
        fn set_recipe(&self, _: &Context, builder: &mut LayoutBuilder, recipe: &Recipe, _: &FocusGroup) {
            for want in recipe {
                let slot = builder.input(0, 0);
                if let Some((item, count)) = want {
                    slot.add(ItemStack::new(*item, *count).unwrap());
                }
            }
        }
    }

    #[derive(Default)]
    struct Heard(Arc<Mutex<Vec<String>>>);
    impl TransferListener for Heard {
        fn before(&self, _: &Context, transfer: &TransferStarted) {
            self.0.lock().unwrap().push(format!("before {}", transfer.max));
            panic!("a broken listener");
        }
        fn after(&self, _: &Context, _: &TransferStarted, moved: bool) {
            self.0.lock().unwrap().push(format!("after {moved}"));
        }
    }

    /// Items, without a game that knows them.
    struct Items;
    impl IngredientHelper for Items {
        fn ingredient_type(&self) -> IngredientType {
            IngredientType::item()
        }
        fn display_name(&self, _: &dyn mod_api::ClientHost, _: &TypedIngredient) -> String {
            String::new()
        }
        fn uid(&self, _: &dyn mod_api::ClientHost, ingredient: &TypedIngredient, _: UidContext) -> Uid {
            Uid::Item(ingredient.item().unwrap().item())
        }
        fn identifier(&self, _: &dyn mod_api::ClientHost, _: &TypedIngredient) -> Identifier {
            Identifier::parse("test:item").unwrap()
        }
    }

    type Did = Arc<Mutex<Vec<(i32, bool)>>>;
    /// Can do everything, or fails.
    struct Handler(Option<Did>);
    impl TransferHandler for Handler {
        fn menu(&self) -> MenuKind {
            MenuKind::Inventory
        }
        fn transfer(&self, _: &Context, transfer: &Transfer, act: bool) -> TransferResult {
            self.0.as_ref().expect("a broken handler").lock().unwrap().push((transfer.id, act));
            Ok(())
        }
    }

    fn layout(cx: &Context, recipe: Recipe) -> RecipeLayout {
        let category: Arc<dyn AnyCategory> = Arc::new(Page);
        let (background, padding) = RecipeLayout::background_of(&*category);
        RecipeLayout::new(cx, &category, Vec::new(), &(Arc::new(recipe) as AnyRecipe), &FocusGroup::default(), background, padding).unwrap()
    }
    /// Slot 0 shows a result, 1 to 4 are for the recipe, 5 to 8 are the player's.
    fn menu(slots: [Option<(ItemKey, u32)>; 8]) -> Menu {
        let slots = slots.into_iter().map(|slot| MenuSlot { stack: slot.and_then(|(item, count)| ItemStack::new(item, count)), changeable: true, result: false });
        Menu { kind: MenuKind::Inventory, handle: None, slots: std::iter::once(MenuSlot { result: true, ..MenuSlot::default() }).chain(slots).collect() }
    }
    fn basic(recipe: std::ops::Range<u32>) -> BasicTransfer {
        BasicTransfer { menu: MenuKind::Inventory, recipe_type: Identifier::parse("test:page").unwrap(), recipe, inventory: 5..9 }
    }
    fn try_it(cx: &Context, info: &dyn TransferInfo, menu: &Menu, recipe: Recipe) -> Result<Request, (TransferErrorType, Option<usize>)> {
        let layout = layout(cx, recipe);
        let transfer = Transfer { id: 1, recipe: layout.recipe(), recipe_type: info.recipe_type(), menu, slots: layout.slots().iter().map(SlotView::new).collect(), max: false };
        plan(cx, info, &transfer).map_err(|error| (error.kind(), error.missing_count()))
    }

    #[test]
    fn a_recipe_is_moved_or_not_for_a_reason() {
        let ids = ["test:a", "test:b"].map(|id| Identifier::parse(id).unwrap());
        let mut game = mod_api::testing::FakeHost::default();
        game.registries.resolve_items(ids.clone()).unwrap();
        let [a, b] = ids.map(|id| (&game as &dyn Host).item_key(&id).unwrap());
        let jei = jei();
        jei.ingredients().register(&Player, vec![], Arc::new(Items), Arc::new(crate::ingredients::items::Renderer), None);
        let cx = Context { host: &Player, jei: &jei };
        let info = basic(1..5);
        const NO: Option<(ItemKey, u32)> = None;
        let op = |from, to, count| Operation { from, to, count };

        let has = menu([NO, NO, NO, NO, Some((a, 5)), Some((b, 1)), NO, NO]);
        let request = try_it(&cx, &info, &has, vec![Some((a, 2)), NO, Some((b, 1))]).unwrap();
        assert_eq!(request.operations, [op(5, 1, 2), op(6, 3, 1)]);
        assert_eq!((request.crafting, request.inventory, request.complete_sets), ((1..5).collect(), (5..9).collect(), true));

        let user = |missing| Err((TransferErrorType::UserFacing, missing));
        let internal = Err((TransferErrorType::Internal, None));
        assert_eq!(try_it(&cx, &info, &has, vec![Some((b, 1)), Some((b, 1)), Some((b, 1))]), user(Some(2)));
        // What is in the crafting slots counts too, but there has to be room for the rest.
        let full = menu([Some((a, 1)), Some((b, 1)), Some((b, 1)), NO, Some((a, 1)), Some((a, 1)), Some((a, 1)), NO]);
        assert_eq!(try_it(&cx, &info, &full, vec![Some((b, 1))]), user(None));
        assert_eq!(try_it(&cx, &info, &full, vec![Some((b, 1)), Some((a, 1))]).unwrap().operations, [op(2, 1, 1), op(1, 2, 1)]);
        // Mistakes of a mod.
        assert_eq!(try_it(&cx, &basic(0..4), &has, vec![Some((a, 1))]), internal);
        assert_eq!(try_it(&cx, &basic(8..12), &has, vec![Some((a, 1))]), internal);
        assert_eq!(try_it(&cx, &basic(1..2), &has, vec![Some((a, 1)), Some((a, 1))]), internal);
        assert_eq!(try_it(&cx, &basic(5..9), &has, vec![Some((a, 1))]), internal);
        let mut stuck = full.clone();
        stuck.slots[1].changeable = false;
        assert_eq!(try_it(&cx, &info, &stuck, vec![Some((a, 1))]), internal);
    }

    #[test]
    fn handlers_and_listeners() {
        let jei = jei();
        let cx = Context { host: &Player, jei: &jei };
        let (heard, did) = (Heard::default(), Did::default());
        let page = Identifier::parse("test:page").unwrap();
        let (seen, menu, layout) = (heard.0.clone(), menu([None; 8]), layout(&cx, vec![]));
        let mut transfers = Transfers::default();
        assert_eq!(transfers.check(&cx, &menu, &layout).unwrap_err().kind(), TransferErrorType::Internal);
        transfers.add_listener(heard);
        transfers.add_universal(Handler(Some(did.clone())));
        assert!(transfers.check(&cx, &menu, &layout).is_ok());
        assert!(transfers.transfer(&cx, &menu, &layout, true));
        let ids: Vec<_> = did.lock().unwrap().iter().map(|did| did.0).collect();
        assert!(ids[1] > ids[0]);
        assert_eq!(did.lock().unwrap().iter().map(|did| did.1).collect::<Vec<_>>(), [false, true]);
        transfers.complete(&cx, ids[1], true);
        transfers.complete(&cx, ids[1], true);
        transfers.complete(&cx, 999_999, true);
        assert_eq!(*seen.lock().unwrap(), ["before true", "after true"]);
        // In spectator mode the button is off and says why, and nothing is asked of anybody.
        WATCHES.set(true);
        assert_eq!(transfers.check(&cx, &menu, &layout).unwrap_err().kind(), TransferErrorType::UserFacing);
        assert!(!transfers.transfer(&cx, &menu, &layout, true));
        WATCHES.set(false);
        assert_eq!((did.lock().unwrap().len(), seen.lock().unwrap().len()), (2, 2));
        // One for this page goes before the one for all pages. A broken one does nothing.
        transfers.add(Handler(None), page);
        assert!(!transfers.transfer(&cx, &menu, &layout, false));
        assert!(transfers.waiting().is_empty());
        let other = Menu { kind: MenuKind::of("minecraft:crafting"), ..menu };
        assert!(!transfers.transfer(&cx, &other, &layout, false));
    }
}
