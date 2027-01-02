//! The part of the mod that runs in the world: what the data packs say, and what every player found out.
pub mod commands;
mod files;
pub mod lectern;
mod messages;
mod names;
mod notice;
pub mod pay;

use crate::json::object;
use crate::log;
use crate::marks::{MARKS, Marks, RESEARCH};
use crate::network::{self, Heard, Known, Told, What};
use crate::recipes::Recipes;
use crate::research::data::{Data, Hook, Trigger};
use crate::research::state::{Change, News, State};
use crate::shelf::{Making, Parts, Raw, Seen, Shelf};
use mod_api::{
    AddServerReloadListenersEvent, DatapackSyncEvent, Host, Identifier, ItemStack, PlayerRef, Registrar, ServerHost, ToClient,
};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(|broken| broken.into_inner())
}

/// Everything that was made of the data packs.
pub struct Made {
    pub shelf: Shelf,
    /// The same for every player's own game.
    pieces: Vec<Told>,
    /// Whether it matters what players pick up.
    picks_up: bool,
}

/// Shared with the listeners that read the data packs.
#[derive(Default)]
pub struct Read {
    raw: Mutex<Raw>,
    functions: Mutex<HashSet<String>>,
    /// Made when somebody needs it, because then the game's tags are there.
    made: Mutex<Option<Arc<Made>>>,
}

#[derive(Default)]
struct Track {
    name: String,
    /// The data for which nothing more can open by itself.
    settled: Option<Arc<Made>>,
    own: Vec<Option<ItemStack>>,
    /// The inventory as an open container last had it.
    menu: Vec<Option<ItemStack>>,
    menus: usize,
    /// Whether they may help themselves to research, as their game last heard it.
    may_grant: bool,
}

#[derive(Default)]
pub struct Server {
    read: Arc<Read>,
    players: Mutex<HashMap<u128, Track>>,
    orders: Mutex<commands::Orders>,
    to_players: OnceLock<ToClient<Told>>,
}

/// When something that a player has not seen before gets its mark.
#[derive(Clone, Copy, PartialEq)]
enum Mark {
    WhenChanged,
    Always,
}

/// How a change is done.
struct How {
    toasts: bool,
    reevaluate: bool,
    marks: Option<Mark>,
}

/// `applyStateChange` of the original.
const NORMAL: How = How { toasts: true, reevaluate: true, marks: Some(Mark::WhenChanged) };

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_millis() as i64)
}

/// `updateVisibilityDrivenUnread` of one book.
fn mark(shelf: &Shelf, marks: &mut Marks, id: &str, before: Option<&Seen>, after: &Seen, now: i64) {
    let Some(book) = shelf.book(id) else { return };
    let (none, new) = (Seen::default(), marks.book(id));
    let before = before.unwrap_or(&none);
    for entry in &after.entries {
        new.unlocked.entry(entry.clone()).or_insert(now);
    }
    for entry in after.entries.difference(&before.entries).filter_map(|entry| book.entry(entry)) {
        marks.entry(id, &entry.category, &entry.id).unread = true;
    }
    for category in after.categories.difference(&before.categories) {
        marks.category(id, category).unread = true;
    }
}

impl Server {
    pub fn connect(&self, to_players: ToClient<Told>) {
        let _ = self.to_players.set(to_players);
    }

    fn tell(&self, host: &mut dyn ServerHost, player: PlayerRef, told: &Told) {
        if let Some(to) = self.to_players.get()
            && let Err(why) = to.send(host, player, told)
        {
            log::warn(&format!("A player's game wasn't told something: {why:?}"));
        }
    }

    pub fn listen(&self, host: &dyn Host, event: &mut AddServerReloadListenersEvent<'_>) {
        if let Err(why) = files::listen(event.listeners, &self.read, host) {
            log::error(&format!("The data packs can't be read: {why}"));
        }
    }

    /// A book, if the books were made. Never waits: the game asks for the name of a book while they are being made too.
    pub fn book_if_made(&self, id: &str) -> Option<Arc<crate::model::Book>> {
        self.read.made.try_lock().ok()?.as_ref()?.shelf.book(id).cloned()
    }

    /// The books, research and structures, made now if nobody needed them before.
    pub fn made(&self, host: &dyn Host) -> Arc<Made> {
        let mut made = lock(&self.read.made);
        if let Some(made) = &*made {
            return made.clone();
        }
        let parts = Parts::new(lock(&self.read.raw).clone(), host);
        let recipes = Recipes::new(host);
        let making =
            Making { host, recipes: &recipes, say: &|text| text.plain(), render: None, sent: false };
        let shelf = Shelf::new(&parts, &making);
        let picks_up = shelf.research.hooks.iter().any(|hook| matches!(hook.trigger, Trigger::ItemAcquired(_)));
        made.insert(Arc::new(Made { pieces: network::pieces(&parts), shelf, picks_up })).clone()
    }

    /// `onDatapackSync`: everything goes to a player who joined, and to everybody after a reload.
    pub fn sync(&self, host: &mut dyn ServerHost, event: &mut DatapackSyncEvent<'_>) {
        for kind in host.recipe_types().iter() {
            if !event.recipe_types.contains(kind) {
                event.recipe_types.push(kind.clone());
            }
        }
        // For somebody who is joining it is too early, nothing arrives yet: `welcome` does it.
        if lock(&self.players).contains_key(&event.player.uuid()) {
            self.tell_all(host, event.player);
        }
    }

    pub fn welcome(&self, host: &mut dyn ServerHost, player: u128) {
        if let Some(player) = self.player(host, player) {
            self.tell_all(host, player);
        }
    }

    fn tell_all(&self, host: &mut dyn ServerHost, player: PlayerRef) {
        let made = self.made(host);
        for piece in &made.pieces {
            self.tell(host, player, piece);
        }
        let hooks = made.shelf.research.hooks.iter();
        let mut wanted: Vec<&String> = hooks
            .filter_map(|hook| if let Trigger::Advancement(id) = &hook.trigger { Some(id) } else { None })
            .collect();
        wanted.sort();
        wanted.dedup();
        let mut all = Vec::new();
        for id in wanted {
            let shown = Identifier::parse(id).ok().and_then(|id| host.advancement(&id)).and_then(|found| found.display);
            if let Some([title, icon]) = shown.and_then(|shown| network::titled(&shown.title, &shown.icon, host)) {
                all.push(Known { id: id.clone(), title, icon });
            }
        }
        self.tell(host, player, &Told::Advancements { all });
        self.tell_rights(host, player);
    }

    /// Tells a player's game whether its buttons for gamemasters work, when that changed.
    fn tell_rights(&self, host: &mut dyn ServerHost, player: PlayerRef) {
        let grant = messages::is_gamemaster(host, player);
        let before = std::mem::replace(&mut lock(&self.players).entry(player.uuid()).or_default().may_grant, grant);
        if before != grant {
            self.tell(host, player, &Told::May { grant });
        }
    }

    fn state(&self, host: &mut dyn ServerHost, player: u128) -> Option<State> {
        RESEARCH.get(host, player).map_err(|why| log::error(&format!("Research can't be read: {why:?}"))).ok()
    }

    /// Changes what is remembered of the books of a player.
    fn with_marks(&self, host: &mut dyn ServerHost, player: u128, change: impl FnOnce(&mut Marks)) {
        let kept = MARKS.get(host, player).and_then(|before| {
            let mut marks = before.clone();
            change(&mut marks);
            if marks != before { MARKS.set(host, player, marks).map(|_| ()) } else { Ok(()) }
        });
        if let Err(why) = kept {
            log::error(&format!("What a player read can't be saved: {why:?}"));
        }
    }

    /// Every change of what a player found out goes through here. It answers whether something changed.
    fn change(&self, host: &mut dyn ServerHost, player: PlayerRef, how: How, change: impl FnOnce(&mut Change)) -> bool {
        let made = self.made(host);
        let (shelf, id) = (&made.shelf, player.uuid());
        let Some(state) = self.state(host, id) else { return false };
        let seen = how.marks.map(|_| shelf.seen(&state));
        let functions = lock(&self.read.functions).clone();
        let has_function = |id: &str| functions.contains(id);
        let before = state.clone();
        let mut going = Change::new(&shelf.research, state, &has_function);
        change(&mut going);
        if how.reevaluate {
            going.reevaluate();
        }
        let Change { state, news, acts, changed, .. } = going;
        lock(&self.players).entry(id).or_default().settled = how.reevaluate.then(|| made.clone());
        if how.toasts && !news.is_empty() {
            self.tell(host, player, &Told::News { all: news.into_iter().map(heard).collect() });
        }
        let after = match how.marks {
            Some(Mark::Always) => true,
            Some(Mark::WhenChanged) => changed,
            None => false,
        }
        .then(|| shelf.seen(&state));
        if state != before
            && let Err(why) = RESEARCH.set(host, id, state)
        {
            log::error(&format!("Research can't be saved: {why:?}"));
            return false;
        }
        if let (Some(seen), Some(after)) = (seen, after) {
            let now = now();
            self.with_marks(host, id, |marks| {
                for (book, after) in &after {
                    mark(shelf, marks, book, seen.get(book), after, now);
                }
            });
        }
        for act in &acts {
            pay::act(host, player, act);
        }
        changed
    }

    /// Whether nothing can open by itself any more, so that nothing needs to be looked at.
    fn is_settled(&self, player: u128, made: &Arc<Made>) -> bool {
        let players = lock(&self.players);
        players.get(&player).and_then(|track| track.settled.as_ref()).is_some_and(|there| Arc::ptr_eq(there, made))
    }

    /// `fire`: something happened that hooks wait for.
    fn fire(&self, host: &mut dyn ServerHost, player: PlayerRef, fits: impl Fn(&dyn Host, &Hook) -> bool) -> bool {
        let made = self.made(host);
        let hooks: Vec<&Hook> = made.shelf.research.hooks.iter().filter(|hook| fits(host, hook)).collect();
        self.fire_all(host, player, &made, &hooks)
    }

    fn fire_all(&self, host: &mut dyn ServerHost, player: PlayerRef, made: &Arc<Made>, hooks: &[&Hook]) -> bool {
        if hooks.is_empty() && self.is_settled(player.uuid(), made) {
            return false;
        }
        if self.is_settled(player.uuid(), made)
            && self.state(host, player.uuid()).is_none_or(|state| !hooks.iter().any(|hook| hook.changes(&state)))
        {
            return false;
        }
        self.change(host, player, NORMAL, |change| hooks.iter().for_each(|hook| change.give(hook)))
    }

    fn player(&self, host: &dyn ServerHost, id: u128) -> Option<PlayerRef> {
        host.player(id)
    }

    pub fn crafted(&self, host: &mut dyn ServerHost, player: u128, stack: &ItemStack) {
        if let Some(player) = self.player(host, player) {
            self.fire(host, player, |host, hook| {
                matches!(&hook.trigger, Trigger::ItemCrafted(item) if crate::game::fits(host, item, stack))
            });
        }
    }

    pub fn advanced(&self, host: &mut dyn ServerHost, player: u128, advancement: &str) {
        // NeoForge only tells of those that have a title and a picture. The others count when the player joins again.
        let shown = Identifier::parse(advancement).ok().and_then(|id| host.advancement(&id)).is_some_and(|found| found.display.is_some());
        if let Some(player) = self.player(host, player).filter(|_| shown) {
            self.fire(host, player, |_, hook| matches!(&hook.trigger, Trigger::Advancement(id) if id == advancement));
        }
    }

    fn acquired(&self, host: &mut dyn ServerHost, player: PlayerRef, stack: &ItemStack) {
        self.fire(host, player, |host, hook| {
            matches!(&hook.trigger, Trigger::ItemAcquired(item) if crate::game::fits(host, item, stack))
        });
    }

    /// `onItemUsed`: true when the use of the thing is over with that.
    pub fn used(&self, host: &mut dyn ServerHost, player: u128, stack: &ItemStack, hand: mod_api::Hand) -> bool {
        let Some(player) = self.player(host, player) else { return false };
        let made = self.made(host);
        let hooks = made.shelf.research.hooks.iter();
        let hooks: Vec<&Hook> = hooks
            .filter(|hook| matches!(&hook.trigger, Trigger::ItemUsed(item) if crate::game::fits(host, item, stack)))
            .collect();
        if hooks.is_empty() && self.is_settled(player.uuid(), &made) {
            return false;
        }
        let group = host.item_cooldown_group(stack);
        if player.is_spectator(host).unwrap_or(false) || player.has_item_cooldown(host, &group).unwrap_or(false) {
            return false;
        }
        let Some(state) = self.state(host, player.uuid()) else { return false };
        let (counting, others): (Vec<&Hook>, Vec<&Hook>) = hooks.iter().copied().partition(|hook| hook.counts(&state));
        let consume = counting.iter().map(|hook| hook.consume).max().unwrap_or(0);
        if consume > stack.count() as i32 {
            self.fire_all(host, player, &made, &others);
            return false;
        }
        if !self.fire_all(host, player, &made, &hooks) || counting.is_empty() {
            return false;
        }
        if consume > 0 && !player.has_infinite_materials(host).unwrap_or(false) {
            let left = stack.clone().shrink(consume as u32);
            pay::hold(host, player, hand, left);
        }
        notice::learned(host, player);
        true
    }

    /// Everything in the inventory that is new or more than it was, in the order of the menu's slots. Nobody looks at
    /// it any more once a player left: a server that stops says goodbye first and closes what they had open after that.
    fn compare(&self, host: &mut dyn ServerHost, player: PlayerRef, stacks: &[Option<ItemStack>], menu: bool) {
        let before = {
            let mut players = lock(&self.players);
            let Some(track) = players.get_mut(&player.uuid()) else { return };
            let there = if menu { &mut track.menu } else { &mut track.own };
            std::mem::replace(there, stacks.to_vec())
        };
        let armour = if menu { 0..0 } else { 36..40 };
        let other_hand = if menu { 0..0 } else { 40..41 };
        for slot in armour.rev().chain(9..36).chain(0..9).chain(other_hand) {
            let old = before.get(slot).and_then(Option::as_ref);
            if let Some(stack) = stacks.get(slot).and_then(Option::as_ref)
                && old.is_none_or(|old| old.same_item(stack) && stack.count() > old.count())
            {
                self.acquired(host, player, stack);
            }
        }
    }

    fn picks_up(&self, host: &dyn ServerHost) -> bool {
        self.made(host).picks_up
    }

    pub fn inventory_changed(&self, host: &mut dyn ServerHost, player: u128, stacks: &[Option<ItemStack>]) {
        let Some(player) = self.player(host, player) else { return };
        if !self.picks_up(host) {
            // Nothing waits for a thing, but the first one still opens what was open for this player already.
            self.fire(host, player, |_, _| false);
            return;
        }
        let menu = lock(&self.players).get(&player.uuid()).is_some_and(|track| track.menus > 0);
        self.compare(host, player, stacks, menu);
    }

    /// An open container looks at the inventory by itself, and starts with nothing: the original counts everything
    /// again.
    pub fn menu_opened(&self, host: &mut dyn ServerHost, player: u128, menu: &str) {
        let Some(player) = self.player(host, player).filter(|_| menu != LECTERN) else { return };
        {
            let mut players = lock(&self.players);
            let Some(track) = players.get_mut(&player.uuid()) else { return };
            track.menus += 1;
            track.menu.clear();
        }
        if self.picks_up(host) {
            let stacks = pay::slots(host, player);
            self.compare(host, player, &stacks, true);
        }
    }

    pub fn menu_closed(&self, host: &mut dyn ServerHost, player: u128, menu: &str) {
        if menu == LECTERN {
            return;
        }
        {
            let mut players = lock(&self.players);
            let Some(track) = players.get_mut(&player) else { return };
            track.menus = track.menus.saturating_sub(1);
            if track.menus > 0 {
                return;
            }
            // `transferState`: what the container saw is known now.
            let seen = std::mem::take(&mut track.menu);
            track.own.resize(track.own.len().max(seen.len()), None);
            for (own, seen) in track.own.iter_mut().zip(seen).take(36) {
                *own = seen;
            }
        }
        if let Some(player) = self.player(host, player).filter(|_| self.picks_up(host)) {
            let stacks = pay::slots(host, player);
            self.compare(host, player, &stacks, false);
        }
    }

    /// A player came into the world: they joined, came back to life, or went to another dimension. Only what is
    /// new of these starts with an inventory that nobody looked at.
    pub fn came(&self, host: &mut dyn ServerHost, player: u128, name: &str, new: bool) {
        if new {
            let mut players = lock(&self.players);
            let may_grant = players.get(&player).is_some_and(|track| track.may_grant);
            players.insert(player, Track { name: name.to_owned(), may_grant, ..Track::default() });
        }
        let Some(player) = self.player(host, player) else { return };
        self.replay(host, player);
        if new && self.picks_up(host) {
            let stacks = pay::slots(host, player);
            self.compare(host, player, &stacks, false);
        }
    }

    pub fn left(&self, player: u128) {
        lock(&self.players).remove(&player);
        lock(&self.orders).forget(player);
    }

    /// `replayAdvancements` when one of them still has something to tell.
    fn replay(&self, host: &mut dyn ServerHost, player: PlayerRef) {
        let made = self.made(host);
        let mut hooks = made.shelf.research.hooks.iter().filter(|hook| matches!(hook.trigger, Trigger::Advancement(_)));
        let Some(state) = self.state(host, player.uuid()) else { return };
        if hooks.any(|hook| hook.waits(&state)) {
            let quiet = How { toasts: false, reevaluate: false, marks: None };
            let done = done_advancements(host, player);
            self.change(host, player, quiet, |change| replay(change, &done));
        }
    }

    /// Nobody plays any more.
    pub fn stopped(&self) {
        lock(&self.players).clear();
        *lock(&self.orders) = Default::default();
        *lock(&self.read.made) = None;
    }
}

const LECTERN: &str = "minecraft:lectern";

fn heard(news: News) -> Heard {
    let (what, id, now) = match news {
        News::Fact(id) => (What::Fact, id, 0),
        News::Value { id, now } => (What::Value, id, now),
        News::Node(id) => (What::Node, id, 0),
        News::Stage(id) => (What::Stage, id, 0),
    };
    Heard { what, id, now }
}

/// The names of the advancements that a player has.
fn done_advancements(host: &mut dyn ServerHost, player: PlayerRef) -> HashSet<String> {
    let all: crate::json::Value =
        player.advancements(host).and_then(|all| serde_json::from_str(&all).ok()).unwrap_or_default();
    let done = object(&all).iter().filter(|(_, progress)| progress["done"] == true).map(|(id, _)| id.clone());
    done.filter(|id| Identifier::parse(id).is_ok_and(|id| host.advancement(&id).is_some())).collect()
}

fn replay(change: &mut Change, done: &HashSet<String>) {
    let data: &Data = change.data;
    for hook in &data.hooks {
        if matches!(&hook.trigger, Trigger::Advancement(id) if done.contains(id)) {
            change.give(hook);
        }
    }
}

pub fn register(registrar: &mut dyn Registrar, server: &Arc<Server>) {
    commands::register(registrar, server);
    let _ = pay::CRUMBS.set(registrar.particle_key("minecraft:item"));
}
