// Clicks of the player of this window: `crate::game::remote::fnr_curios_playing`. Their own game shows at once what a click
// does, and tells the server what it thinks happened.
use ::mod_api::Host;
use ::mod_curios::inventory::Worn;
use ::mod_curios::server::Wearer;
use ::mod_curios::slots::{Side, on};
use ::mod_curios::view::{self, Asked, Layout, OWN};
use ::mod_curios::{client, rules};
use ::std::cell::RefCell;
use ::std::sync::Arc;

use super::*;
use crate::game::api_values::{TryIntoApi, TryIntoEngine};
use crate::game::native_hooks::fnr_curios_clicks::{self as clicks, Both, Click};

type Stack = Option<ItemStack>;

/// The extra slots have these numbers in the game's own list of slots. They are among those of an open chest, because the
/// game has a spare place for such a slot when no chest is open.
pub const FIRST: usize = 310;
const LAST: usize = FIRST + 189;

/// The number of an extra slot, from 0.
pub fn extra(slot: usize) -> Option<usize> {
    (FIRST..=LAST).contains(&slot).then(|| slot - FIRST)
}

/// What the window shows now, when it's the one with the extra slots.
#[derive(Clone)]
pub struct Shown {
    pub entity: u32,
    pub worn: Arc<Worn>,
    pub layout: Arc<Layout>,
}

/// Whether the inventory is what's on the screen, and not a chest or so. A mod's window has a `container` too, so it needs no line of its
/// own here. `mod_screen` can't be asked: the game leaves it filled after such a window was closed.
pub fn is_inventory(game: &Game<'_>) -> bool {
    game.screen == Screen::Inventory
        && game.station.is_none()
        && game.container.is_none()
        && !game.mount_active()
        && game.craft_size != 3
}

pub fn shown(game: &Game<'_>) -> Option<Shown> {
    view::shown()?;
    if !is_inventory(game) {
        return None;
    }
    let entity = game.player.as_ref()?.entity_id as u32;
    let worn = client::worn(entity)?;
    let layout = view::layout_shown(&worn)?;
    Some(Shown { entity, worn, layout })
}

::std::thread_local! {
    /// The stacks as the game has them, so that a picture doesn't make them anew.
    static STACKS: RefCell<Option<(Arc<Worn>, Arc<Layout>, Vec<Stack>)>> = const { RefCell::new(None) };
}

fn stacks_of<T>(game: &Game<'_>, shown: &Shown, ask: impl FnOnce(&[Stack]) -> T) -> T {
    STACKS.with_borrow_mut(|known| {
        let is_new = known.as_ref().is_none_or(|(worn, layout, _)| !Arc::ptr_eq(worn, &shown.worn) || !Arc::ptr_eq(layout, &shown.layout));
        if is_new {
            let read = |place: &view::Place| place.stack(&shown.worn).and_then(|stack| stack.try_into_engine(game.items()).ok());
            let stacks = shown.layout.places.iter().map(read).collect();
            *known = Some((shown.worn.clone(), shown.layout.clone(), stacks));
        }
        ask(known.as_ref().map_or(&[], |(_, _, stacks)| stacks))
    })
}

/// What is in an extra slot.
pub fn stack(game: &Game<'_>, slot: usize) -> Stack {
    let shown = shown(game)?;
    stacks_of(game, &shown, |stacks| stacks.get(extra(slot)?).cloned().flatten())
}

::std::thread_local! {
    /// While the game draws the slots, another mod may have them show something else.
    static DRAWS: ::std::cell::Cell<bool> = const { ::std::cell::Cell::new(false) };
}

/// Gives how it was before.
pub fn draws(now: bool) -> bool {
    DRAWS.replace(now)
}

/// What the game asks: what is in an extra slot, or what it shows while it's drawn.
pub fn seen(game: &Game<'_>, slot: usize) -> Stack {
    let look = || {
        let shown = DRAWS.get().then(|| shown(game)).flatten()?;
        looks(game, &shown, shown.layout.places.get(extra(slot)?)?)
    };
    look().unwrap_or_else(|| stack(game, slot))
}

/// What another mod has this slot show. None when nobody changes it.
pub fn looks(game: &Game<'_>, shown: &Shown, place: &view::Place) -> Option<Stack> {
    let look = ::mod_curios::looks::of(&place.id)?;
    let host: &dyn Host = game;
    let slot = place.slot(&shown.worn, host.entity(shown.entity));
    let shows = look.shows(game, slot, place.stack(&shown.worn));
    Some(shows.and_then(|stack| stack.try_into_engine(game.items()).ok()))
}

/// The same, but None for every other slot.
pub fn copy(game: &Game<'_>, slot: usize) -> Option<Stack> {
    extra(slot).map(|_| stack(game, slot))
}

/// The number a slot has in the original's window.
fn number(slot: usize, places: usize) -> Option<usize> {
    Some(match slot {
        200 => 0,
        100..=103 => slot - 99,
        560..=563 => slot - 555,
        564 => 45,
        9..=35 => slot,
        0..=8 => slot + 36,
        _ => OWN + extra(slot).filter(|extra| *extra < places)?,
    })
}

/// Runs `run` on the window with every slot. What it changes is shown when `keep` says so.
fn with<T>(game: &mut Game<'_>, shown: &Shown, keep: bool, run: impl FnOnce(&mut Both<'_>) -> Option<T>) -> Option<T> {
    let host: &dyn Host = game;
    let wearer = Wearer::of(host, host.entity(shown.entity)?)?;
    let places = &shown.layout.places;
    let before: Vec<Stack> = stacks_of(game, shown, <[Stack]>::to_vec);
    let mut all = clicks::all(places.len());
    for (index, stack) in before.iter().enumerate() {
        all.load_slot(index, stack.clone());
    }
    let asked = Asked { places: places.clone(), worn: shown.worn.clone(), wearer, creative: game.instabuild(), side: Side::Client };
    let mut answer = None;
    view::ask_about(asked, || {
        game.menu_session(|own, env, _| {
            answer = run(&mut Both { own, all: &mut all, env });
            Some(keep && answer.is_some())
        })
    });
    if keep && answer.is_some() {
        let changed: Vec<(usize, _)> = (0..places.len())
            .filter(|index| all.slot(*index) != before[*index].as_ref())
            .filter_map(|index| Some((index, all.slot(index).map(TryIntoApi::try_into_api).transpose().ok()?)))
            .collect();
        if !changed.is_empty() {
            client::change(shown.entity, |worn| {
                for (index, stack) in changed {
                    places[index].put(worn, stack);
                }
            });
        }
    }
    answer
}

fn has_kinds(game: &Game<'_>, shown: &Shown, stack: &ItemStack) -> bool {
    let host: &dyn Host = game;
    let Some(wearer) = host.entity(shown.entity).and_then(|entity| Wearer::of(host, entity)) else { return false };
    let Ok(stack) = stack.try_into_api() else { return false };
    !rules::kinds_for(host, &on(Side::Client), &stack, Some((wearer.entity, &wearer.kind))).is_empty()
}

fn changed(before: &[Stack], after: &[Stack]) -> Vec<(i16, Stack)> {
    let changed: Vec<i16> = (0..after.len()).filter(|slot| before[*slot] != after[*slot]).map(|slot| slot as i16).collect();
    open_hash_order(&changed).into_iter().map(|slot| (slot, after[slot as usize].clone())).collect()
}

/// Clicks in the window. None when it isn't this one.
pub fn click(game: &mut Game<'_>, ops: &[(Option<usize>, i32, Input)]) -> Option<bool> {
    let shown = shown(game)?;
    if game.detached_menu().is_some() {
        return Some(false);
    }
    let mut all = Vec::with_capacity(ops.len());
    for &(slot, button, input) in ops {
        let kinds = input == Input::QuickMove
            && slot.and_then(|slot| game.slot_view(slot)).is_some_and(|stack| has_kinds(game, &shown, &stack));
        let slot = match slot {
            Some(slot) => match number(slot, shown.layout.places.len()) {
                Some(number) => number as i32,
                None => return Some(false),
            },
            None => -999,
        };
        all.push((Click { slot, button, input }, kinds));
    }
    let split = game.split_click(ops);
    let carried = game.carried.clone();
    // The server refuses such a click too: nothing is shown before it answers.
    let refused = || all.iter().map(|(click, _)| (click.slot as i16, click.button, click.input, Vec::new(), carried.clone())).collect();
    let sent = with(game, &shown, true, |both| {
        let thrown = both.own.dropped.len();
        let mut sent: Vec<Predicted> = Vec::with_capacity(all.len());
        for (click, kinds) in &all {
            let before = both.stacks();
            both.click(click, *kinds)?;
            sent.push((click.slot as i16, click.button, click.input, changed(&before, &both.stacks()), both.own.carried.clone()));
        }
        Some((sent, both.own.dropped.len() > thrown))
    });
    let (sent, threw) = sent.unwrap_or_else(|| (refused(), false));
    game.send_clicks(0, sent);
    if game.input_made_pointer_event()
        && let Some(split) = split
        && game.split_done(split)
    {
        game.input_feedback(::horizon_client::input_source::Feedback::ItemStackSplit);
    }
    if threw {
        game.swing_hand(Hand::Main, SwingAnimation::DEFAULT);
    }
    Some(true)
}

/// Shift and a double click. False when it isn't this window.
pub fn move_all(game: &mut Game<'_>, slot: usize, moved: &ItemStack) -> bool {
    let Some(shown) = shown(game) else { return false };
    let Some(clicked) = number(slot, shown.layout.places.len()) else { return true };
    let kinds = has_kinds(game, &shown, moved);
    let sent = with(game, &shown, true, |both| {
        let mut sent: Vec<Predicted> = Vec::new();
        for slot in 0..OWN + shown.layout.places.len() {
            if both.is_same(slot, clicked, moved) {
                let before = both.stacks();
                both.click(&Click { slot: slot as i32, button: 0, input: Input::QuickMove }, kinds)?;
                sent.push((slot as i16, 0, Input::QuickMove, changed(&before, &both.stacks()), both.own.carried.clone()));
            }
        }
        Some(sent)
    });
    game.send_clicks(0, sent.unwrap_or_default());
    true
}

/// Whether a drag takes this slot too. None when it isn't this window.
pub fn accepts(game: &mut Game<'_>, slot: usize, kind: i32, dragged: usize) -> Option<bool> {
    let shown = shown(game)?;
    let number = number(slot, shown.layout.places.len());
    Some(with(game, &shown, false, |both| Some(both.accepts(number?, kind, dragged))).unwrap_or(false))
}

/// What a drag shows. The outer None is for another window, the inner one for no drag.
#[allow(clippy::type_complexity)]
pub fn dragging(game: &mut Game<'_>) -> Option<Option<(Vec<(usize, (u32, bool))>, u32)>> {
    let shown = shown(game)?;
    let Some((kind, slots)) = game.inv_drag.clone() else { return Some(None) };
    let numbers: Option<Vec<usize>> = slots.iter().map(|slot| number(*slot, shown.layout.places.len())).collect();
    let Some(numbers) = numbers else { return Some(None) };
    let preview = with(game, &shown, false, |both| both.preview(kind, &numbers));
    // A single slot isn't a drag yet, and a slot that takes nothing shows what it had: as the game's own screens do it.
    Some(preview.map(|(counts, left)| (slots.into_iter().zip(counts).filter_map(|(slot, count)| Some((slot, count?))).collect(), left)))
}
