// How the window with the extra slots looks, and its buttons: `crate::game::native_hooks::fnr_curios_screen`. It is
// `CuriosScreen`, drawn over the player's own inventory, which has the same picture in the original.
use ::horizon_client::text::Text;
use ::horizon_client::widgets::{self, Narratable, key_of};
use ::mod_api::{ClientHost, Host};
use ::mod_curios::net::{self, Shows, ToggleRender, Window};
use ::mod_curios::view::{self, Turn};
use ::mod_curios::{settings, slots};
use ::std::cell::Cell;

use super::*;
use crate::game::api_values::{TryIntoApi, TryIntoEngine};
use crate::game::remote::fnr_curios_playing::{self as playing, Shown};

const PICTURE: &str = "curios:gui/curios/inventory";

type Spot = [f32; 4];

fn is_in((x, y): (f32, f32), [left, top, width, height]: Spot) -> bool {
    x >= left && x < left + width && y >= top && y < top + height
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Button {
    /// Between the inventory and the window with the extra slots.
    Curios,
    Cosmetics,
    Next,
    Previous,
    /// The eye of an extra slot.
    Eye(usize),
}

/// The button of the inventory and of the creative one.
fn curios_button(game: &Game, batch: &HudBatch) -> Option<Spot> {
    let client = settings::all().client;
    if !client.button {
        return None;
    }
    let (left, top) = game.inventory_origin(batch);
    let (plain, creative) = client.corner.places();
    if game.creative_inventory_open() {
        let [x, y] = [0, 1].map(|axis| (creative[axis] + client.creative_offset[axis]) as f32);
        return Some([left + x + 2.0, top + y + 70.0, 8.0, 8.0]);
    }
    if !playing::is_inventory(game) {
        return None;
    }
    let [x, y] = [0, 1].map(|axis| (plain[axis] + client.offset[axis]) as f32);
    Some([left + x + 2.0, top + y + 85.0, 10.0, 10.0])
}

/// Where the eyes are. They go away with their slots when the recipe book lies over those: in the original they stay behind
/// and float over the book (PORT.md, B47).
fn eyes(game: &Game, batch: &HudBatch, shown: &Shown) -> Vec<(usize, Spot)> {
    if game.recipe_book_flags().is_some_and(|(is_open, _)| is_open) {
        return Vec::new();
    }
    let (left, top) = game.inventory_origin(batch);
    let eye = |place: &view::Place| [left + place.x as f32 + 12.0, top + place.y as f32 - 1.0, 8.0, 8.0];
    shown.layout.places.iter().enumerate().filter(|(_, place)| place.toggle).map(|(index, place)| (index, eye(place))).collect()
}

/// The buttons only the window with the extra slots has. A page button that has nowhere to go takes no click.
fn buttons(game: &Game, batch: &HudBatch, shown: &Shown) -> Vec<(Button, Spot, bool)> {
    let (left, top) = game.inventory_origin(batch);
    let page = view::shown().map_or(0, |shows| shows.page);
    let mut all = Vec::new();
    if shown.layout.has_cosmetics {
        all.push((Button::Cosmetics, [left - 27.0, top - 18.0, 20.0, 17.0], true));
    }
    if shown.layout.pages > 1 {
        all.push((Button::Next, [left - 17.0, top + 2.0, 11.0, 12.0], page + 1 < shown.layout.pages));
        all.push((Button::Previous, [left - 28.0, top + 2.0, 11.0, 12.0], page > 0));
    }
    all.extend(eyes(game, batch, shown).into_iter().map(|(index, spot)| (Button::Eye(index), spot, true)));
    all
}

/// Whether the mouse is on an eye: the slot below it doesn't count then.
pub fn on_an_eye(game: &Game, batch: &HudBatch, x: f32, y: f32) -> bool {
    view::shown().is_some()
        && playing::shown(game).is_some_and(|shown| eyes(game, batch, &shown).iter().any(|(_, spot)| is_in((x, y), *spot)))
}

fn part(game: &Game, batch: &mut HudBatch, [x, y]: [f32; 2], from: [i32; 2], [width, height]: [i32; 2]) {
    let to = [x, y, width as f32, height as f32];
    batch.texture_blit(&game.gui.atlas, PICTURE, to, from.map(|at| at as f32), [256.0; 2]);
}

fn sprite(game: &Game, batch: &mut HudBatch, name: &str, [x, y, width, height]: Spot) {
    let atlas = &game.gui.atlas;
    let Some(sprite) = atlas.gui_lookup(name) else { return };
    game.native_sprite(batch, name, [0.0, 0.0, sprite.w as f32, sprite.h as f32], [x, y, width, height], None);
}

fn narrate(name: &str, spot: Spot, active: bool) {
    widgets::target(spot);
    if widgets::narrating() {
        widgets::narratable(|| Narratable::button("", spot, active).key(key_of(&("curios", name))));
    }
}

/// `CuriosScreen.extractBackground`, after the picture of the inventory and the player in it, and then the buttons.
pub fn background(game: &Game, batch: &mut HudBatch) {
    let Some(shown) = playing::shown(game) else { return };
    let (left, top) = game.inventory_origin(batch);
    calm_wheel(game);
    let paged = shown.layout.pages > 1;
    let grid = &shown.layout.grid;
    let columns = grid.len() as i32;
    if shown.layout.has_cosmetics {
        part(game, batch, [left - 31.0, top - 23.0], [32, 0], [28, 24]);
    }
    let mut x = -33 - (columns - 1) * 18;
    let height = 7 + grid.first().copied().unwrap_or(0) * 18 + if paged { 8 } else { 0 };
    let mut back = |x: i32, from: i32| {
        part(game, batch, [left + x as f32, top], [from, 0], [25, height]);
        part(game, batch, [left + x as f32, top + height as f32], [from, 159], [25, 7]);
    };
    for column in 0..columns {
        back(x, if column == 0 { 91 } else { 98 });
        if columns == 1 {
            back(x + 7, 98);
        }
        x += if column == 0 { 25 } else { 18 };
    }
    x -= columns * 18;
    let y = top + if paged { 15.0 } else { 7.0 };
    for rows in grid {
        part(game, batch, [left + x as f32, y], [7, 7], [18, rows * 18]);
        x += 18;
    }
    for place in shown.layout.places.iter().filter(|place| place.cosmetic) {
        part(game, batch, [left + place.x as f32 - 1.0, top + place.y as f32 - 1.0], [32, 50], [18, 18]);
    }
    let mouse = game.cursor.pixel();
    for (button, spot, active) in buttons(game, batch, &shown) {
        let hovered = is_in(mouse, spot);
        match button {
            Button::Cosmetics => {
                let on = view::shown().is_some_and(|shows| shows.cosmetics);
                let name = format!("curios:cosmetic_{}{}", if on { "on" } else { "off" }, if hovered { "_highlighted" } else { "" });
                sprite(game, batch, &name, spot);
                narrate("cosmetics", spot, true);
            }
            Button::Next | Button::Previous => {
                let mut from = [if button == Button::Next { 43 } else { 32 }, 25];
                if !active {
                    from[1] += 12;
                } else if hovered {
                    from[0] += 22;
                }
                part(game, batch, [spot[0], spot[1]], from, [11, 12]);
                narrate(if button == Button::Next { "next" } else { "previous" }, spot, active);
            }
            Button::Eye(_) | Button::Curios => {}
        }
    }
}

/// The button of the inventory, and the pictures of empty extra slots. True when the extra slots are drawn next.
pub fn under_slots(game: &mut Game, batch: &mut HudBatch) -> bool {
    // This is already the time that it asked for.
    if playing::draws(false) {
        playing::draws(true);
        return false;
    }
    if let Some(spot) = curios_button(game, batch) {
        let small = if game.creative_inventory_open() { "_small" } else { "" };
        let hovered = if is_in(game.cursor.pixel(), spot) { "_highlighted" } else { "" };
        sprite(game, batch, &format!("curios:button{small}{hovered}"), spot);
        narrate("curios", spot, true);
    }
    let Some(shown) = playing::shown(game) else { return false };
    playing::draws(true);
    let (left, top) = game.inventory_origin(batch);
    let dragged = game.inv_drag.as_ref().map(|(_, slots)| slots.clone()).unwrap_or_default();
    let kinds = slots::on(slots::Side::Client);
    for (index, place) in shown.layout.places.iter().enumerate() {
        let is_filled = playing::looks(game, &shown, place).map_or(place.stack(&shown.worn).is_some(), |shows| shows.is_some());
        if is_filled || dragged.contains(&(playing::FIRST + index)) {
            continue;
        }
        let Some(kind) = kinds.types.get(&place.id) else { continue };
        sprite(game, batch, &kind.icon, [left + place.x as f32, top + place.y as f32, 16.0, 16.0]);
    }
    true
}

fn red(text: Text) -> (Text, u32) {
    (text, rgba(255, 85, 85, 255))
}

/// `CurioSlot.getSlotTooltip`.
fn slot_lines(shown: &Shown, place: &view::Place) -> Vec<(Text, u32)> {
    let (first, rest) = place.id.split_at(place.id.chars().next().map_or(0, char::len_utf8));
    let plain = format!("{}{}", first.to_uppercase(), rest.to_lowercase());
    let mut lines = vec![(Text::translate_with_fallback(&format!("curios.identifier.{}", place.id), &plain, &[]), u32::MAX)];
    if place.cosmetic {
        lines.push((Text::translate("curios.cosmetic", &[]), rgba(255, 85, 255, 255)));
    }
    if !place.is_active(&shown.worn) {
        lines.push(red(Text::translate("curios.tooltip.inactive", &[])));
    }
    lines
}

/// The eyes, over everything, and what the mouse points at. False when the game does the rest itself.
pub fn on_top(game: &mut Game, batch: &mut HudBatch) -> bool {
    let Some(shown) = playing::shown(game) else { return false };
    let mouse = game.cursor.pixel();
    let all = buttons(game, batch, &shown);
    for (button, [x, y, ..], _) in &all {
        if let Button::Eye(index) = button {
            let place = &shown.layout.places[*index];
            let drawn = shown.worn.get(&place.id).is_some_and(|handler| handler.is_drawn(place.index));
            part(game, batch, [*x, *y], [if drawn { 75 } else { 83 }, 0], [8, 8]);
            narrate(&format!("eye{index}"), [*x, *y, 8.0, 8.0], true);
        }
    }
    let line = |key: &str, with: &[Text]| [(Text::translate(key, with), u32::MAX)];
    if let Some((button, spot, _)) = all.into_iter().rev().find(|(_, spot, _)| is_in(mouse, *spot)) {
        match button {
            Button::Eye(_) => game.draw_tooltip_lines(batch, &line("gui.curios.toggle", &[]), mouse.0, mouse.1),
            Button::Cosmetics => {
                let text = Text::translate("gui.curios.toggle.cosmetics", &[]);
                ::horizon_client::ui::tooltip_menu(batch, &game.gui.atlas, &[text], mouse, spot);
            }
            _ => {
                let page = view::shown().map_or(0, |shows| shows.page) + 1;
                let numbers = [page, shown.layout.pages].map(|number| Text::literal(number.to_string()));
                game.draw_tooltip_lines(batch, &line("gui.curios.page", &numbers), mouse.0, mouse.1);
            }
        }
        return true;
    }
    let Some(slot) = game.slot_at(batch, mouse.0, mouse.1) else { return true };
    if game.ghost_stack(slot).is_some() {
        return false;
    }
    let place = playing::extra(slot).and_then(|index| shown.layout.places.get(index));
    // Unlike in every other window, what is held doesn't matter: the original asks the wrong window for it.
    let shows = place.and_then(|place| playing::looks(game, &shown, place)).unwrap_or_else(|| game.slot_view(slot));
    match (shows, place) {
        (Some(stack), Some(place)) if !place.is_active(&shown.worn) => {
            let mut lines = game.stack_tooltip_lines(&stack, false, false);
            lines.push((Text::literal(""), u32::MAX));
            lines.push(red(Text::translate("curios.tooltip.inactive", &[])));
            game.draw_tooltip_lines(batch, &lines, mouse.0, mouse.1);
        }
        (Some(stack), _) => game.draw_stack_tooltip(batch, &stack, mouse.0, mouse.1),
        (None, Some(place)) => {
            let mut lines = slot_lines(&shown, place);
            if let Some(look) = ::mod_curios::looks::of(&place.id) {
                let host: &dyn Host = game;
                let slot = place.slot(&shown.worn, host.entity(shown.entity));
                let own = lines.into_iter().filter_map(|(text, colour)| Some((text.try_into_api().ok()?, colour))).collect();
                let changed = look.lines(game, slot, own, game.settings.file.bool("advancedItemTooltips"));
                lines = changed.into_iter().filter_map(|(text, colour)| Some((text.try_into_engine(&()).ok()?, colour))).collect();
            }
            game.draw_tooltip_lines(batch, &lines, mouse.0, mouse.1);
        }
        (None, None) => {}
    }
    true
}

fn send(game: &mut Game, what: &Window) {
    let host: &mut dyn ClientHost = game;
    if let Some(tokens) = net::tokens()
        && let Err(refusal) = tokens.window.send(host, what)
    {
        ::log::warn!("curios: the server doesn't hear of the window: {refusal:?}");
    }
}

fn held(game: &mut Game) -> net::Saved {
    let held = game.carried.take();
    net::pack(held.as_ref().and_then(|held| held.try_into_api().ok()).as_ref())
}

/// A press of the mouse. True when a button took it.
pub fn press(game: &mut Game, right: bool) -> bool {
    // Buttons only listen to the left one.
    if right {
        return false;
    }
    let Some(batch) = game.batch_for_size() else { return false };
    let mouse = game.cursor.input();
    if curios_button(game, &batch).is_some_and(|spot| is_in(mouse, spot)) {
        game.audio.play_button_click();
        if playing::shown(game).is_some() {
            back(game);
        } else {
            close_book(game);
            let held = held(game);
            send(game, &Window::Open(held));
        }
        return true;
    }
    let Some(shown) = playing::shown(game) else { return false };
    let pressed = buttons(game, &batch, &shown).into_iter().find(|(_, spot, active)| *active && is_in(mouse, *spot));
    let Some((button, ..)) = pressed else { return false };
    game.audio.play_button_click();
    match button {
        Button::Next => send(game, &Window::NextPage),
        Button::Previous => send(game, &Window::PreviousPage),
        Button::Cosmetics => {
            if let Some(shows) = view::shown() {
                view::set_shown(Some(Shows { cosmetics: !shows.cosmetics, ..shows }));
            }
            send(game, &Window::ToggleCosmetics);
        }
        Button::Eye(index) => {
            let place = &shown.layout.places[index];
            let toggle = ToggleRender { id: place.id.clone(), index: place.index as i32 };
            let host: &mut dyn ClientHost = game;
            if let Some(tokens) = net::tokens() {
                let _ = tokens.toggle.send(host, &toggle);
            }
        }
        Button::Curios => {}
    }
    true
}

/// The button in the window itself: back to the inventory, with what is held.
fn back(game: &mut Game) {
    let stack = game.carried.clone();
    let held = held(game);
    view::set_shown(None);
    send(game, &Window::Close(held));
    game.craft_grid.fill(None);
    if game.instabuild() {
        game.enter_creative_screen();
    } else {
        game.build_screen();
    }
    game.carried = stack;
}

/// The recipe book goes away first when it's open.
fn close_book(game: &mut Game) {
    if !playing::is_inventory(game) || !game.level.recipe_book.open[0] {
        return;
    }
    game.level.recipe_book.open[0] = false;
    let filtering = game.level.recipe_book.filtering[0];
    let settings = ::horizon_protocol::packets::recipes::RecipeBookChangeSettings { book_type: 0, open: false, filtering };
    game.send(::horizon_protocol::packets::play::Serverbound::RecipeBookChangeSettings(settings));
    game.build_screen();
}

::std::thread_local! {
    static WHEEL: Cell<i32> = const { Cell::new(0) };
}

/// `scrollCooldown` goes down with every picture in one of five ticks.
fn calm_wheel(game: &Game) {
    let host: &dyn ClientHost = game;
    if WHEEL.get() > 0 && (host.millis() / 50) % 5 == 0 {
        WHEEL.set(WHEEL.get() - 1);
    }
}

fn wheel(game: &mut Game, mouse: [f32; 2], amount: f64) {
    let (Some(shown), Some(batch)) = (playing::shown(game), game.batch_for_size()) else { return };
    let (left, top) = game.inventory_origin(&batch);
    let [x, y] = mouse;
    let inside = x < left && x > left - shown.layout.width as f32 && y > top && y < top + 166.0;
    if shown.layout.pages > 1 && inside && WHEEL.get() <= 0 {
        send(game, if amount == -1.0 { &Window::NextPage } else { &Window::PreviousPage });
        WHEEL.set(2);
    }
}

/// What came since the last tick.
pub fn tick(game: &mut Game) {
    for turn in view::turns() {
        match turn {
            Turn::Opened => {
                if game.screen != Screen::Inventory {
                    let carried = game.carried.take();
                    game.set_screen(Screen::Inventory);
                    game.capture(false);
                    game.carried = carried;
                }
                game.build_screen();
            }
            Turn::Key if game.screen == Screen::Playing => send(game, &Window::Open(net::pack(None))),
            Turn::Key => {
                let writes = game.recipe_ui.search.as_ref().is_some_and(|search| search.focused);
                if playing::shown(game).is_some() && !writes {
                    game.remote_close_container();
                    game.set_screen(Screen::Playing);
                    game.capture(true);
                }
            }
            Turn::Wheel { mouse, amount } => wheel(game, mouse, amount),
        }
    }
}

/// `CPacketDestroy`: Shift and a click on the creative inventory's bin.
pub fn destroys(game: &mut Game) {
    if !game.creative_inventory_open() || !game.has_shift_down() {
        return;
    }
    let Some(batch) = game.batch_for_size() else { return };
    if Game::creative_trash_hovered(&batch, game.cursor.input()) {
        send(game, &Window::DestroyAll);
    }
}
