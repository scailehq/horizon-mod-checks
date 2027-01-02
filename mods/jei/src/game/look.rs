// What JEI wants to know of the player's own game, and Horizon tells no mod: `crate::game::native_hooks::fnr_jei_look`.
use ::horizon_client::text::ClickEvent;
use ::mod_jei::link::{self, Said};

use ::horizon_client::items::ItemStack;

use super::{Game, HudBatch, Screen};
use crate::game::api_values::TryIntoEngine;

/// The smallest pop-up is this wide. While one slides in, the room for all of it is kept free.
const TOAST: f32 = 160.0;

/// Before a frame of a screen, and before each key.
pub fn look(game: &Game) {
    link::set_typing(types(game));
    link::set_book_tabs(tabs(game));
    link::set_said(said(game));
}

/// `ItemStackListFactory.create` shows an operator's things in more cases than the game does.
fn operator(game: &Game) {
    link::set_operator(game.settings.operator_items_tab || game.can_use_game_master_blocks());
}

/// Whether letters go into a text box of the screen: what `Game::focused_text_edit` chooses.
fn types(game: &Game) -> bool {
    match game.screen {
        Screen::Chat | Screen::CommandBlock | Screen::Social => true,
        Screen::Inventory => game.mod_browser_typing() || game.recipe_search_focused() || game.station_typing(),
        Screen::Creative => game.mod_browser_typing() || (game.creative_screen.tab().search && !game.creative_ignore_text),
        _ => false,
    }
}

/// The tabs on the open recipe book. The first of its buttons is as wide as they are.
fn tabs(game: &Game) -> usize {
    if game.screen == Screen::Inventory { crate::game::recipe_book::fnr_jei_book::tabs(game) } else { 0 }
}

/// What is below the mouse in the chat, and all of the words that do the same.
fn said(game: &Game) -> Option<Said> {
    if game.screen != Screen::Chat {
        return None;
    }
    let (x, y) = game.cursor.input();
    let (x, y) = (f64::from(x), f64::from(y));
    let (width, height) = game.gui_size();
    let at = |x: f64, y: f64| game.ui.chat.style_at(&game.gui.atlas.font, height as i32, x, y);
    let style = at(x, y)?;
    let command = match &style.click {
        Some(ClickEvent::RunCommand(command)) => Some(command.clone()),
        _ => None,
    };
    let item = style.hover_item.as_ref().map(|item| item.to_string());
    if command.is_none() && item.is_none() {
        return None;
    }
    // The chat doesn't say where its words are. So the mouse looks around, a pixel at a time.
    let far = |step: [f64; 2]| (1..=width as i32).take_while(|&by| at(x + step[0] * f64::from(by), y + step[1] * f64::from(by)).as_ref() == Some(&style)).last().unwrap_or(0);
    let [left, right, up, down] = [[-1.0, 0.0], [1.0, 0.0], [0.0, -1.0], [0.0, 1.0]].map(far);
    Some(Said { command, item, area: [x as i32 - left, y as i32 - up, left + right + 1, up + down + 1] })
}

/// Draws pop-ups with the game's own code, and looks where they are.
pub fn toasts(game: &mut Game, batch: &mut HudBatch, draw: impl FnOnce(&mut Game, &mut HudBatch)) -> ::core::ops::ControlFlow<()> {
    ::std::thread_local! {
        static DRAWING: ::std::cell::Cell<bool> = const { ::std::cell::Cell::new(false) };
    }
    if DRAWING.get() {
        return ::core::ops::ControlFlow::Continue(());
    }
    // This runs in every frame, also without a screen or a pop-up.
    operator(game);
    pick_up(game);
    crate::game::stations::fnr_jei_images::draw(game, batch);
    let from = batch.vertices.len();
    DRAWING.set(true);
    draw(game, batch);
    DRAWING.set(false);
    drawn(batch, from);
    ::core::ops::ControlFlow::Break(())
}

/// In creative mode's inventory the mouse is the player's own: `ServerCommandUtil.mousePickupItemStack`.
fn pick_up(game: &mut Game) {
    let Some(stack) = link::take_pick_up() else { return };
    let Ok(new) = stack.try_into_engine(game.items()) else { return };
    let alike = |there: &ItemStack| ItemStack { count: 1, ..there.clone() } == ItemStack { count: 1, ..new.clone() };
    let most = ::horizon_client::menu::item_max_stack(Some(&game.loop_context), game.items(), &new);
    game.carried = Some(match game.carried.take() {
        Some(there) if alike(&there) => ItemStack { count: most.min(there.count + new.count).max(there.count), ..there },
        _ => new,
    });
}

/// The pop-ups that were drawn since the batch had `from` points.
fn drawn(batch: &HudBatch, from: usize) {
    let (mut left, mut down) = (f32::MAX, 0.0_f32);
    // The one with the name of a song is at the left.
    for point in batch.vertices.get(from..).unwrap_or_default().iter().filter(|point| point.pos[0] > batch.width / 2.0) {
        left = left.min(point.pos[0]);
        down = down.max(point.pos[1]);
    }
    if down > 0.0 {
        link::add_toasts([(batch.width - left).max(TOAST), down].map(|side| side.ceil() as u32));
    }
}
