//! The window with the extra slots: `CuriosMenu`. Where each slot is, which page a player looks at, and what goes in and
//! out. In the original it's a window of its own. Here it's the player's own inventory that shows more, because Horizon has
//! no window in which both the extra slots and the player's 2 by 2 grid work.
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};

use mod_api::{EntityRef, Host, ItemStack, MenuContainer, MenuPart, MenuSlotPickupEvent, MenuSlotRulesEvent, PlayerRef, ServerHost};

use crate::curio;
use crate::inventory::Worn;
use crate::net::{self, OneState, Shows, ToggleRender, Window};
use crate::rules::Slot;
use crate::server::{self, Wearer};
use crate::settings::Limits;
use crate::slots::{Side, on};

/// The name of the original's window. Rules for the slots hang on it.
pub const MENU: &str = "curios:curios_container";

/// The key that opens the window.
pub const KEY: &str = "open";

/// The inventory's own slots, before the first extra one.
pub const OWN: usize = 46;

/// One extra slot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub id: String,
    pub index: usize,
    pub cosmetic: bool,
    /// From the corner of the window.
    pub x: i32,
    pub y: i32,
    /// Whether it has the small button that hides what's in it.
    pub toggle: bool,
}

impl Place {
    pub fn stack<'a>(&self, worn: &'a Worn) -> Option<&'a ItemStack> {
        let handler = worn.get(&self.id)?;
        if self.cosmetic { handler.cosmetics.get(self.index) } else { handler.stacks.get(self.index) }
    }

    pub fn put(&self, worn: &mut Worn, stack: Option<ItemStack>) {
        let Some(handler) = worn.get_mut(&self.id) else { return };
        let stacks = if self.cosmetic { &mut handler.cosmetics } else { &mut handler.stacks };
        if let Some(place) = stacks.now.get_mut(self.index) {
            *place = stack;
        }
    }

    /// `CurioSlot.getSlotContext`: a slot that can't be hidden always counts as shown.
    pub fn slot(&self, worn: &Worn, wearer: Option<EntityRef>) -> Slot<'_> {
        let visible = self.cosmetic || !self.toggle || worn.get(&self.id).is_some_and(|handler| handler.is_drawn(self.index));
        Slot { id: &self.id, wearer, index: self.index as i32, cosmetic: self.cosmetic, visible }
    }

    pub fn is_active(&self, worn: &Worn) -> bool {
        worn.get(&self.id).is_some_and(|handler| handler.is_active(self.index))
    }
}

/// What `CuriosMenu.setPage` makes of what somebody wears.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Layout {
    pub places: Vec<Place>,
    /// The slots of the other pages, each with its page.
    pub others: Vec<(i32, Place)>,
    /// How many slots each column has.
    pub grid: Vec<i32>,
    pub width: i32,
    pub pages: i32,
    pub has_cosmetics: bool,
}

pub fn layout(worn: &Worn, limits: Limits, page: i32, cosmetics: bool) -> Layout {
    let most = limits.most_on_a_page.max(1);
    let shown = || worn.handlers.iter().filter(|handler| handler.visible);
    let visible = shown().map(|handler| handler.size() as i32).sum::<i32>();
    let start = page.saturating_mul(most);
    let on_page = most.min(visible - start);
    let needed = (f64::from(on_page) / 8.0).ceil() as i32;
    // `Mth.clamp`, also when the least is more than the most.
    let columns = needed.max(on_page.min(limits.least_columns)).min(8);
    let width = 14 + 18 * columns;
    let pages = (f64::from(visible) / f64::from(most)).ceil() as i32;
    let top = if pages > 1 { 16 } else { 8 };
    let mut out = Layout { width, pages, has_cosmetics: worn.handlers.iter().any(|handler| handler.cosmetic), ..Layout::default() };
    let (mut column, mut row) = (1, 1);
    let mut number = 0;
    for handler in shown() {
        let cosmetic = cosmetics && handler.cosmetic;
        for index in 0..handler.size() {
            let place = Place {
                id: handler.id.clone(),
                index,
                cosmetic,
                x: (column - 1) * 18 + 7 - width,
                y: top + (row - 1) * 18,
                toggle: handler.toggle_render,
            };
            if (start..start.saturating_add(most)).contains(&number) {
                out.places.push(place);
                match out.grid.get_mut(column as usize - 1) {
                    Some(slots) => *slots += 1,
                    None => out.grid.push(1),
                }
                if column == columns {
                    column = 1;
                    row += 1;
                } else {
                    column += 1;
                }
            } else {
                out.others.push((number / most, place));
            }
            number += 1;
        }
    }
    out
}

/// What a player looks at, on the server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Open {
    page: i32,
    cosmetics: bool,
}

static OPEN: Mutex<Option<HashMap<u128, Open>>> = Mutex::new(None);

fn open<T>(ask: impl FnOnce(&mut HashMap<u128, Open>) -> T) -> T {
    ask(OPEN.lock().unwrap_or_else(|broken| broken.into_inner()).get_or_insert_default())
}

/// Whether this player has the window open, as the server knows it.
pub fn is_open(player: u128) -> bool {
    open(|open| open.contains_key(&player))
}

/// The slots a player sees now, on the server.
pub fn seen_by(player: u128, worn: &Worn) -> Option<Layout> {
    let seen = open(|open| open.get(&player).copied())?;
    Some(layout(worn, crate::settings::all().limits, seen.page, seen.cosmetics))
}

/// `ServerPlayer.openMenu`: the first page, never the cosmetics.
pub fn opened(host: &mut dyn ServerHost, player: PlayerRef) {
    open(|open| open.insert(player.uuid(), Open { page: 0, cosmetics: false }));
    net::send_shows(host, player, Shows { open: true, opens: true, page: 0, cosmetics: false });
}

/// True when it was open.
pub fn closed(player: u128) -> bool {
    open(|open| open.remove(&player)).is_some()
}

pub fn left(player: u128) {
    closed(player);
}

/// Tells a player's own game what the window shows. After [`closed`] it says so too.
pub fn tell(host: &mut dyn ServerHost, player: PlayerRef) {
    let seen = open(|open| open.get(&player.uuid()).copied());
    let shows = Shows { open: seen.is_some(), opens: false, page: seen.map_or(0, |seen| seen.page), cosmetics: seen.is_some_and(|seen| seen.cosmetics) };
    net::send_shows(host, player, shows);
}

pub fn set_page(host: &mut dyn ServerHost, player: PlayerRef, page: i32) {
    let known = open(|open| open.get_mut(&player.uuid()).map(|seen| seen.page = page)).is_some();
    if known {
        tell(host, player);
    }
}

/// What a player did with the window. Opening and closing need more of the game: `src/game/window.rs` does them, and `None`
/// is what is left here.
pub fn asked(host: &mut dyn ServerHost, player: PlayerRef, what: &Window) {
    let Some(wearer) = Wearer::player(host, player) else { return };
    let uuid = player.uuid();
    match what {
        Window::Open(held) => wants(uuid, Wants::Open(net::unpack(held))),
        Window::Close(held) => wants(uuid, Wants::Close(net::unpack(held))),
        Window::NextPage | Window::PreviousPage => {
            let Some(seen) = open(|open| open.get(&uuid).copied()) else { return };
            let pages = layout(&server::worn(&wearer), crate::settings::all().limits, seen.page, seen.cosmetics).pages;
            let page = if *what == Window::NextPage { (seen.page + 1).min(pages - 1) } else { (seen.page - 1).max(0) };
            set_page(host, player, page);
        }
        Window::ToggleCosmetics => {
            open(|open| open.get_mut(&uuid).map(|seen| seen.cosmetics = !seen.cosmetics));
            if is_open(uuid) {
                tell(host, player);
            }
        }
        Window::DestroyAll => server::destroy_all(host, &wearer),
    }
}

/// `CPacketToggleRender`.
pub fn toggle_render(host: &mut dyn ServerHost, player: PlayerRef, toggle: &ToggleRender) {
    let Some(wearer) = Wearer::player(host, player) else { return };
    let Ok(index) = usize::try_from(toggle.index) else { return };
    let now = server::change(host, &wearer, |worn| {
        let drawn = worn.get_mut(&toggle.id)?.renders.get_mut(index)?;
        *drawn = !*drawn;
        Some(*drawn)
    });
    if let Some(value) = now {
        let state = OneState { entity: wearer.entity.id() as i32, id: toggle.id.clone(), index: toggle.index, drawn: true, value };
        net::send_state(host, wearer.entity, wearer.player, &state);
    }
}

/// `resetSlots`: the number of slots changed while somebody looks.
pub fn slots_changed(host: &mut dyn ServerHost, player: PlayerRef) {
    if is_open(player.uuid()) {
        tell(host, player);
    }
}

/// What must be done on a player's own turn: with what they hold, which a creative player's game decides.
#[derive(Clone, Debug, PartialEq)]
pub enum Wants {
    Open(Option<ItemStack>),
    Close(Option<ItemStack>),
    /// `checkQuickMove`: what is in this slot goes on to that page, in the next tick.
    Move { page: i32, from: usize },
    /// They went to another dimension, which closes it.
    Left,
}

static WANTS: Mutex<Vec<(u128, Wants)>> = Mutex::new(Vec::new());

pub fn wants(player: u128, what: Wants) {
    WANTS.lock().unwrap_or_else(|broken| broken.into_inner()).push((player, what));
}

/// Whether nobody has the window open and nobody wants something of it. A tick costs only this then.
pub fn is_quiet() -> bool {
    WANTS.lock().unwrap_or_else(|broken| broken.into_inner()).is_empty() && open(|open| open.is_empty())
}

pub fn wanted_by(player: u128) -> Vec<Wants> {
    let mut all = WANTS.lock().unwrap_or_else(|broken| broken.into_inner());
    if all.iter().all(|(one, _)| *one != player) {
        return Vec::new();
    }
    let (own, others) = std::mem::take(&mut *all).into_iter().partition(|(one, _)| *one == player);
    *all = others;
    own.into_iter().map(|(_, what): (u128, Wants)| what).collect()
}

/// `findAvailableSlot`: the page where this stack still finds a place.
pub fn other_page(host: &dyn Host, wearer: &Wearer, worn: &Worn, layout: &Layout, stack: &ItemStack) -> Option<i32> {
    let most = crate::events::most_on_a_stack(host, stack);
    let same = |there: &&ItemStack| there.item() == stack.item() && there.components() == stack.components();
    let joins = |place: &Place| place.stack(worn).filter(same).is_some_and(|there| there.count() < most.min(99));
    if most > 1
        && let Some((page, _)) = layout.others.iter().find(|(_, place)| joins(place))
    {
        return Some(*page);
    }
    let slots = on(Side::Server);
    let takes = |place: &Place| {
        place.stack(worn).is_none() && curio::may_equip(host, &slots, place.slot(worn, Some(wearer.entity)), &wearer.kind, stack)
    };
    layout.others.iter().find(|(_, place)| takes(place)).map(|(page, _)| *page)
}

/// What a player's own game shows.
static SHOWN: RwLock<Option<Shows>> = RwLock::new(None);

/// What a player's own game still has to do with its screen, in its next tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Turn {
    /// The server opened the window.
    Opened,
    /// The key was pressed.
    Key,
    /// The wheel was turned with the mouse here.
    Wheel { mouse: [f32; 2], amount: f64 },
}

static TURNS: Mutex<Vec<Turn>> = Mutex::new(Vec::new());

pub fn turn(turn: Turn) {
    TURNS.lock().unwrap_or_else(|broken| broken.into_inner()).push(turn);
}

pub fn turns() -> Vec<Turn> {
    std::mem::take(&mut *TURNS.lock().unwrap_or_else(|broken| broken.into_inner()))
}

pub fn set_shown(shows: Option<Shows>) {
    if shows.is_none_or(|shows| !shows.open) {
        LAST.take();
    }
    *SHOWN.write().unwrap_or_else(|broken| broken.into_inner()) = shows.filter(|shows| shows.open);
}

/// What the server says of the window.
pub fn told(shows: Shows) {
    if shows.opens {
        turn(Turn::Opened);
    }
    if shows.opens || !shows.open || shown().is_some() {
        set_shown(Some(Shows { opens: false, ..shows }));
    }
}

/// The window as this player's own game has it. None when it isn't open.
pub fn shown() -> Option<Shows> {
    *SHOWN.read().unwrap_or_else(|broken| broken.into_inner())
}

/// What a layout was made from, and the layout.
type Last = (Arc<Worn>, Limits, Shows, Arc<Layout>);

thread_local! {
    /// The last layout since the window opened, so that a picture doesn't ask for it for every slot.
    static LAST: RefCell<Option<Last>> = const { RefCell::new(None) };
    static ASKED: RefCell<Option<Asked>> = const { RefCell::new(None) };
}

/// Where the slots are in this player's own game.
pub fn layout_shown(worn: &Arc<Worn>) -> Option<Arc<Layout>> {
    let shows = shown()?;
    let limits = crate::settings::limits_seen();
    LAST.with_borrow_mut(|last| {
        if let Some((known, for_limits, for_shows, layout)) = last
            && Arc::ptr_eq(known, worn)
            && (*for_limits, *for_shows) == (limits, shows)
        {
            return Some(layout.clone());
        }
        let mut new = layout(worn, limits, shows.page, shows.cosmetics);
        // `CuriosMenu.hasCosmetics`: a window that had cosmetic slots once keeps their button, also when a reload took them.
        new.has_cosmetics |= last.as_ref().is_some_and(|(.., before)| before.has_cosmetics);
        let new = Arc::new(new);
        *last = Some((worn.clone(), limits, shows, new.clone()));
        Some(new)
    })
}

/// Whose slots a click is about, for the rules below.
#[derive(Clone)]
pub struct Asked {
    pub places: Vec<Place>,
    pub worn: Arc<Worn>,
    pub wearer: Wearer,
    pub creative: bool,
    pub side: Side,
}

/// The rules below answer for this player while `run` goes on.
pub fn ask_about<T>(asked: Asked, run: impl FnOnce() -> T) -> T {
    struct End;
    impl Drop for End {
        fn drop(&mut self) {
            ASKED.with_borrow_mut(Option::take);
        }
    }
    ASKED.set(Some(asked));
    let _end = End;
    run()
}

/// What may go in and out of the extra slots: `CurioSlot.mayPlace` and `mayPickup`.
pub struct Rules;

#[mod_api::horizon_part]
impl MenuPart for Rules {
    fn menu_slot_rules(&self, host: &dyn Host, event: &mut MenuSlotRulesEvent<'_>) {
        if event.container != MenuContainer::Main {
            return;
        }
        let asked = ASKED.with_borrow(Clone::clone);
        // Behind them is the player's own grid, which takes everything.
        if let Some(asked) = asked
            && let Some(place) = asked.places.get(event.slot)
        {
            let slot = place.slot(&asked.worn, Some(asked.wearer.entity));
            event.may_place = curio::may_equip(host, &on(asked.side), slot, &asked.wearer.kind, event.stack);
        }
    }

    fn menu_slot_pickup(&self, host: &dyn Host, event: &mut MenuSlotPickupEvent<'_>) {
        if event.container != MenuContainer::Main {
            return;
        }
        let asked = ASKED.with_borrow(Clone::clone);
        if let Some(asked) = asked
            && let Some(place) = asked.places.get(event.slot)
        {
            let slot = place.slot(&asked.worn, Some(asked.wearer.entity));
            event.may_pickup = curio::may_unequip(host, slot, asked.creative, Some(event.stack));
        }
    }
}

#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;
