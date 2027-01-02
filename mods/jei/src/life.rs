//! JEI from the first to the last moment of the game: when it starts and stops, and what Horizon tells it
//! meanwhile. `JustEnoughItemsClient`, `StartEventObserver`, `EventRegistration` and `JeiStarter`.
use crate::api::{Context, TooltipBuilder, plugins};
use crate::chat;
use crate::config::file::Shared;
use crate::config::sorting::{self, Sorting};
use crate::config::{self, CLIENT, COLORS, Config, DEBUG, MOD_NAMES};
use crate::gui::grid_tooltip::IngredientInTooltip;
use crate::input::{self, MOD};
use crate::list::filter::{Filter, Orders, mod_order, type_order};
use crate::list::keep::{Bookmarks, HideList, History, Shelf, world_folder};
use crate::list::sides::Toggles;
use crate::log;
use crate::net;
use crate::ui::{Deed, Ui, run};
use mod_api::text::TextClick;
use mod_api::{ClientFolder, ClientHost, ClientModifiers, ConfigPath, ConnectionType, DrawContext, ScreenView, Text};
use std::cell::RefCell;
use std::sync::Arc;

/// `StartEventObserver`: JEI starts once the player is in the world and the server's recipes are there.
#[derive(Debug, Default)]
struct Moments {
    started: bool,
    logged_in: bool,
    recipes: bool,
    /// Whether the recipes are the server's, and not those of the player's own game.
    synced: bool,
}
#[derive(Debug, PartialEq)]
enum Step {
    Nothing,
    Start,
    Restart,
}
impl Moments {
    fn logged_in(&mut self, waits: bool) -> Step {
        (self.logged_in, self.recipes) = (true, false);
        self.ready(waits)
    }
    /// `any`: the server sent some, and didn't only stop sending them.
    fn recipes(&mut self, any: bool, waits: bool) -> Step {
        let had = std::mem::replace(&mut self.synced, any);
        self.recipes = true;
        if self.started && (had || any) { Step::Restart } else { self.ready(waits) }
    }
    fn ready(&mut self, waits: bool) -> Step {
        if self.started || !self.logged_in || (waits && !self.recipes) { Step::Nothing } else { Step::Start }
    }
    fn set_started(&mut self, started: bool) {
        *self = Self { started, synced: self.synced, ..Self::default() };
    }
    fn logged_out(&mut self) {
        *self = Self::default();
    }
}

/// The files with settings, and when each was written.
const FILES: [&str; 4] = [CLIENT.name, DEBUG.name, MOD_NAMES.name, COLORS.name];

struct Orderings {
    pages: Arc<Sorting>,
    mods: Arc<Sorting>,
    types: Arc<Sorting>,
}

#[derive(Default)]
struct Life {
    moments: Moments,
    ui: Option<Ui>,
    /// What the player switched on or off, for when JEI starts again.
    toggles: Option<Toggles>,
    format: config::ModNames,
    orders: Option<Orderings>,
    written: [[u64; 2]; 4],
    has_settings: bool,
    ticks: u32,
    /// The settings that need a new start when they change.
    needs_start: Option<[bool; 2]>,
    /// The screen that is open. None: none is.
    open: Option<&'static str>,
}

thread_local! {
    static LIFE: RefCell<Life> = RefCell::default();
}

/// Does something with JEI. None when that is happening already: a tooltip that JEI draws, for one,
/// makes Horizon ask JEI about it.
fn with<T>(what: &str, run: impl FnOnce(&mut Life) -> T) -> Option<T> {
    LIFE.with(|life| {
        let mut life = life.try_borrow_mut().ok()?;
        log::guard(|| format!("JEI failed: {what}"), || run(&mut life))
    })
}
/// The same, only while a world is open.
fn with_ui<T>(what: &str, run: impl FnOnce(&mut Ui) -> T) -> Option<T> {
    with(what, |life| life.ui.as_mut().map(run)).flatten()
}

fn waits_for_recipes(host: &dyn ClientHost) -> bool {
    // In Java also for a server with the same mod loader, because NeoForge always says it when there are none.
    net::jei_on_server(host)
}
fn needs_start(config: &Config) -> [bool; 2] {
    [config.recipes.show_tag_recipes, config.cheating.show_hidden]
}

impl Life {
    fn step(&mut self, host: &dyn ClientHost, step: Step) {
        match step {
            Step::Nothing => {}
            Step::Start => self.start(host),
            Step::Restart => self.restart(host),
        }
    }
    fn restart(&mut self, host: &dyn ClientHost) {
        if self.moments.started {
            self.stop(host);
            self.start(host);
        }
    }
    fn stop(&mut self, host: &dyn ClientHost) {
        if let Some(mut ui) = self.ui.take() {
            ui.save(host);
            ui.started.stop(host);
            self.toggles = Some(ui.sides.toggles);
        }
        crate::jei::set_running(None);
        input::forget_held();
        self.moments.set_started(false);
    }
    fn start(&mut self, host: &dyn ClientHost) {
        net::take_hidden_changed();
        let orders = self.orders.get_or_insert_with(|| {
            let player = host.local_player().map(|player| uuid(player.uuid()));
            Orderings {
                pages: Arc::new(Sorting::new("recipe-category-sort-order.ini", sorting::recipe_pages, true, player.clone())),
                mods: Arc::new(Sorting::new("ingredient-list-mod-sort-order.ini", mod_order, false, player.clone())),
                types: Arc::new(Sorting::new("ingredient-list-type-sort-order.ini", type_order, true, player)),
            }
        });
        let started = crate::load::start(host, plugins(), orders.pages.clone());
        let jei = started.jei.clone();
        jei.mod_names().set_format(self.format.mod_name.format.clone());
        let cx = &Context { host, jei: &jei };
        let folder = Shared(host);
        let world = host.client_session().client_server().and_then(|server| world_folder(&server));
        let shelf = Shelf { bookmarks: Bookmarks::load(cx, &folder, world.as_deref()), history: History::load(cx, &folder, world.as_deref()) };
        let hidden = HideList::load(cx, &folder);
        let mut filter = Filter::new(cx, Orders { mods: orders.mods.clone(), types: orders.types.clone() });
        filter.set_matches(started.search.clone());
        // The original makes the file with their order now, not at the first look.
        jei.recipes().order(cx);
        let mut ui = Ui::new(host, started, filter, shelf, hidden, self.toggles.take());
        crate::jei::set_running(Some(jei));
        ui.started.tell_ready(host);
        if let Some(words) = self.check_recipes(host) {
            ui.wish(Deed::Say(words));
        }
        self.ui = Some(ui);
        self.needs_start = Some(needs_start(&config::get()));
        self.moments.set_started(true);
    }
    /// `verifyClientRecipes`: says so when the recipes can't be the server's.
    fn check_recipes(&self, host: &dyn ClientHost) -> Option<Text> {
        let brand = host.client_session().client_server_brand();
        let same_loader = host.server_connection_type() == Some(ConnectionType::Horizon);
        let none = || host.recipe_types().iter().all(|kind| host.recipes_of_type(kind).is_empty());
        let (key, color, names) = warning(self.moments.synced, none, net::jei_on_server(host), same_loader, brand.as_deref())?;
        let mut words = Text::translate(key, if names { vec![Text::literal(brand.unwrap_or_default())] } else { vec![] });
        words.style.color = Some(color.into());
        log::warn(format_args!("{}", host.text_string(&words).unwrap_or_default()));
        config::get().advanced.recipe_sync_warning.then_some(words)
    }
    /// Reads the settings, all or what was changed outside the game.
    fn read_settings(&mut self, host: &dyn ClientHost) {
        let folder = &Shared(host);
        let words = &|key: &str| host.translate(key);
        // Horizon keeps the files closed until the game runs.
        let first = !std::mem::replace(&mut self.has_settings, true);
        let changed: [bool; 4] = std::array::from_fn(|i| {
            let now = written(host, FILES[i]);
            std::mem::replace(&mut self.written[i], now) != now || first
        });
        if changed[0] {
            config::put(CLIENT.load(folder, None, words));
        }
        if changed[1] {
            config::put_debug(DEBUG.load(folder, None, words));
        }
        if changed[2] {
            self.format = MOD_NAMES.load(folder, None, words);
            if let Some(ui) = &self.ui {
                ui.started.jei.mod_names().set_format(self.format.mod_name.format.clone());
            }
        }
        if changed[3] {
            config::put_colors(COLORS.load(folder, None, words));
        }
        // Reading may have written them.
        self.written = FILES.map(|name| written(host, name));
    }
    fn tick(&mut self, host: &dyn ClientHost) {
        self.ticks += 1;
        if config::take_unsaved() {
            CLIENT.save(&Shared(host), &config::get(), &|key| host.translate(key));
            self.written[0] = written(host, CLIENT.name);
        } else if self.ticks.is_multiple_of(20) {
            self.read_settings(host);
        }
        if self.needs_start.is_some_and(|before| before != needs_start(&config::get())) || (self.moments.started && net::take_hidden_changed()) {
            self.restart(host);
        }
        let open = self.open.is_some();
        if let Some(ui) = &mut self.ui {
            ui.tick(host, open);
            if let Some((false, who_may)) = net::take_told() {
                ui.forbid_cheats();
                for words in forbidden(&who_may) {
                    ui.wish(Deed::Say(words));
                }
                ui.wish(Deed::CloseScreen);
            }
        }
    }
}

fn uuid(id: u128) -> String {
    let id = format!("{id:032x}");
    [&id[..8], &id[8..12], &id[12..16], &id[16..20], &id[20..]].join("-")
}
/// When its own file and the first one, which JEI makes itself in `default`, were last changed.
fn written(host: &dyn ClientHost, name: &str) -> [u64; 2] {
    ["jei/client", "jei/client/default"].map(|folder| {
        let stat = ConfigPath::new(&format!("{folder}/{name}")).and_then(|path| host.config_files().stat(&path));
        stat.ok().flatten().map_or(0, |stat| stat.modified_millis)
    })
}
/// Which words, in which colour, and whether they name the server's kind.
fn warning(synced: bool, none: impl FnOnce() -> bool, on_server: bool, same_loader: bool, brand: Option<&str>) -> Option<(&'static str, &'static str, bool)> {
    if synced {
        return none().then_some(("jei.message.server.recipe.sync.error", "red", false));
    }
    Some(if !on_server && same_loader {
        ("jei.message.server.recipe.sync.jei.missing", "red", true)
    } else if brand == Some("vanilla") {
        ("jei.message.server.recipe.sync.vanilla", "yellow", false)
    } else {
        ("jei.message.server.recipe.sync.unavailable", "red", true)
    })
}
/// `ClientCheatPermissionHandler`.
fn forbidden(who_may: &[String]) -> Vec<Text> {
    let enabled = if who_may.is_empty() { "disabled" } else { "enabled" };
    let keys = ["jei.chat.error.no.cheat.permission.1".to_owned(), format!("jei.chat.error.no.cheat.permission.{enabled}")];
    let red = |key: String| {
        let mut words = Text::translate(key, vec![]);
        words.style.color = Some("red".into());
        words
    };
    keys.into_iter().chain(who_may.iter().cloned()).map(red).collect()
}
/// Opens the folder with settings.
pub(crate) const FOLDER: &str = "jei_internal_folder";

/// `openMissingConfigScreen`: settings are changed in files, unless a player has a mod for it that the
/// pack doesn't have. So this says where the files are.
pub(crate) fn no_settings_screen() -> Text {
    let mut words = Text::translate("jei.message.mezzConfigGui", vec![]);
    words.style.color = Some("dark_blue".into());
    words.style.underlined = Some(true);
    words.style.click = Some(TextClick::OpenUrl("https://www.curseforge.com/minecraft/mc-mods/mezzconfiggui".into()));
    let mut folder = Text::translate("jei.message.config.folder", vec![]);
    folder.style.color = Some("white".into());
    folder.style.underlined = Some(true);
    // Words can't open a folder in Horizon, but a command of JEI's own can.
    folder.style.click = Some(TextClick::RunCommand(FOLDER.into()));
    words.append(Text::literal("\n")).append(folder)
}

// What Horizon tells.

pub(crate) fn logged_in(host: &dyn ClientHost) {
    with("starting", |life| {
        life.read_settings(host);
        let step = life.moments.logged_in(waits_for_recipes(host));
        life.step(host, step);
    });
}
pub(crate) fn recipes(host: &dyn ClientHost, any: bool) {
    with("starting", |life| {
        let step = life.moments.recipes(any, waits_for_recipes(host));
        life.step(host, step);
    });
}
pub(crate) fn logged_out(host: &dyn ClientHost) {
    with("stopping", |life| {
        life.stop(host);
        // Another world starts with the player's own choices, as far as they aren't kept in a file.
        life.moments.logged_out();
        life.open = None;
        net::forget_hidden();
    });
}
pub(crate) fn resources_reloaded(host: &dyn ClientHost) {
    crate::gui::colors::reload(host);
    with("starting again", |life| life.restart(host));
}
pub(crate) fn tick(host: &mut dyn ClientHost) {
    with("a tick", |life| life.tick(host));
    let deeds = with_ui("a tick", Ui::take_deeds).unwrap_or_default();
    for deed in deeds {
        log::guard(|| format!("JEI failed: {deed:?}"), || run(host, deed.clone()));
    }
}
/// Another screen is there: `onGuiChanged`.
pub(crate) fn screen(host: &dyn ClientHost, view: &ScreenView) {
    with("a new screen", |life| {
        life.open = Some(view.id);
        if view.slots > 0 && !life.moments.started && host.local_player().is_some() {
            log::error(format_args!("A Screen is opening but JEI hasn't started yet. Something has caused the events before it to fail, so JEI is starting very late: {:?}", life.moments));
            life.start(host);
        }
        if let Some(ui) = &mut life.ui {
            ui.screen_changed(host, is_ours(view) && ui.covers());
        }
    });
}
pub(crate) fn screen_closed(host: &dyn ClientHost) {
    with("a closed screen", |life| {
        life.open = None;
        if let Some(ui) = &mut life.ui {
            ui.screen_changed(host, false);
        }
    });
}
fn is_ours(view: &ScreenView) -> bool {
    view.id == "mod" && view.menu.is_none_or(|menu| menu == MOD)
}

/// Before a screen is drawn. True: JEI's window is there instead.
pub(crate) fn before_frame(host: &dyn ClientHost, view: &ScreenView) -> bool {
    crate::gui::tooltip::forget_last();
    with_ui("before a frame", |ui| {
        ui.before_frame(host, view);
        ui.covers()
    }) == Some(true)
}
pub(crate) fn background(host: &dyn ClientHost, draw: &mut dyn DrawContext) {
    with_ui("drawing", |ui| ui.draw_background(host, draw));
}
pub(crate) fn foreground(host: &dyn ClientHost, draw: &mut dyn DrawContext, view: &ScreenView) {
    let mouse = view.mouse.map(f64::from);
    with_ui("drawing", |ui| ui.draw_foreground(host, draw, mouse));
}
/// After the screen, also when it wasn't drawn.
pub(crate) fn after_frame(host: &dyn ClientHost, draw: &mut dyn DrawContext, view: &ScreenView) {
    let mouse = view.mouse.map(f64::from);
    with_ui("drawing", |ui| {
        if ui.covers() {
            let [width, height] = draw.size();
            draw.fill_gradient([0.0, 0.0, width, height], 0xc010_1010, 0xd010_1010);
            ui.draw_window(host, draw, mouse);
            ui.draw_foreground(host, draw, mouse);
        } else if view.id == "chat" {
            let jei = ui.started.jei.clone();
            draw_link(&Context { host, jei: &jei }, mouse);
        }
        let jei = ui.started.jei.clone();
        crate::gui::tooltip::draw_last(&Context { host, jei: &jei }, draw);
    });
}
/// `ChatIngredientTooltip`: an ingredient that is named in the chat shows as it does in the lists.
fn draw_link(cx: &Context, mouse: [f64; 2]) {
    let Some(ingredient) = linked().and_then(|link| link.find(cx)) else { return };
    let mut tooltip = TooltipBuilder::new();
    tooltip.add_component(IngredientInTooltip(ingredient.clone()));
    cx.jei.ingredients().tooltip(cx.host, &mut tooltip, &ingredient);
    tooltip.show(cx, mouse.map(|at| at.floor() as i32));
}
fn linked() -> Option<chat::Link> {
    chat::Link::of_command(crate::link::said()?.command.as_deref()?)
}
/// A tooltip of the game or another mod is about to show. True: it may not.
pub(crate) fn hides_tooltip(host: &dyn ClientHost) -> bool {
    with_ui("a tooltip", |ui| {
        let jei = ui.started.jei.clone();
        ui.is_pinned() || crate::gui::tooltip::has_last() || linked().is_some_and(|link| link.find(&Context { host, jei: &jei }).is_some())
    }) == Some(true)
}
pub(crate) fn makes_effects_small(host: &dyn ClientHost, areas: &[crate::api::Rect]) -> bool {
    with_ui("the effects", |ui| ui.makes_effects_small(host, areas)) == Some(true)
}

pub(crate) fn key(host: &dyn ClientHost, view: &ScreenView, key: &str, modifiers: u32, late: bool) -> bool {
    if !late {
        input::hold(key, true);
    }
    with_ui("a key", |ui| ui.key_pressed(host, view, key, ClientModifiers::new(modifiers), late)) == Some(true)
}
pub(crate) fn key_released(key: &str) {
    input::hold(key, false);
    with_ui("a key", |ui| ui.key_released(key));
}
pub(crate) fn typed(host: &dyn ClientHost, letter: char) -> bool {
    with_ui("a letter", |ui| ui.typed(host, letter)) == Some(true)
}
pub(crate) fn is_typing(host: &dyn ClientHost) -> bool {
    with_ui("a letter", |ui| ui.is_typing(host)) == Some(true)
}
pub(crate) fn mouse_pressed(host: &dyn ClientHost, view: &ScreenView, button: i32, modifiers: u32) -> bool {
    with_ui("a click", |ui| ui.mouse_pressed(host, view, button, ClientModifiers::new(modifiers))) == Some(true)
}
pub(crate) fn mouse_released(host: &dyn ClientHost, view: &ScreenView, button: i32, modifiers: u32) -> bool {
    with_ui("a click", |ui| ui.mouse_released(host, view, button, ClientModifiers::new(modifiers))) == Some(true)
}
pub(crate) fn mouse_dragged(host: &dyn ClientHost, view: &ScreenView, button: i32, by: [f32; 2], modifiers: u32) -> bool {
    with_ui("a drag", |ui| ui.mouse_dragged(host, view, button, by.map(f64::from), ClientModifiers::new(modifiers))) == Some(true)
}
pub(crate) fn mouse_scrolled(host: &dyn ClientHost, view: &ScreenView, by: [f64; 2], modifiers: u32) -> bool {
    with_ui("the wheel", |ui| ui.mouse_scrolled(host, view, by, ClientModifiers::new(modifiers))) == Some(true)
}

/// A line comes into the chat: names of ingredients become something to click on.
pub(crate) fn said(host: &dyn ClientHost, words: &Text) -> Option<Text> {
    let plain = host.text_string(words).ok()?;
    let jei = crate::jei::running();
    chat::with_links(jei.as_ref().map(|jei| Context { host, jei }).as_ref(), &plain)
}
/// The command behind such a name: `JeiChatItemLinkRecipeLookup`. True: it is JEI's.
pub(crate) fn command(host: &dyn ClientHost, line: &str) -> bool {
    let line = line.trim_start_matches('/');
    if line == FOLDER {
        if !host.open_folder(ClientFolder::Config) {
            log::warn(format_args!("The folder with settings can't be opened"));
        }
        return true;
    }
    if line.split(' ').next() != Some(chat::COMMAND) {
        return false;
    }
    if let Some(link) = chat::Link::of_command(line) {
        with_ui("a link", |ui| ui.show_link(host, &link));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_starts_when_the_recipes_are_there() {
        let mut moments = Moments::default();
        assert_eq!(moments.logged_in(true), Step::Nothing);
        assert_eq!(moments.recipes(true, true), Step::Start);
        moments.set_started(true);
        // `/reload` sends them again.
        assert_eq!(moments.recipes(true, true), Step::Restart);
        moments.logged_out();
        // A server without JEI sends nothing.
        assert_eq!(moments.logged_in(false), Step::Start);
        moments.set_started(true);
        assert_eq!(moments.recipes(false, false), Step::Nothing, "there were none before either");
    }
    #[test]
    fn it_doesnt_start_twice() {
        let mut moments = Moments::default();
        assert_eq!(moments.recipes(true, true), Step::Nothing, "the player isn't there yet");
        moments.set_started(true);
        assert_eq!(moments.logged_in(false), Step::Nothing);
    }
    #[test]
    fn what_it_says_about_the_recipes() {
        let key = |warning: Option<(&'static str, &str, bool)>| warning.map(|(key, ..)| key.rsplit("sync.").next().unwrap());
        assert_eq!(key(warning(true, || false, true, true, None)), None);
        assert_eq!(key(warning(true, || true, true, true, None)), Some("error"));
        assert_eq!(key(warning(false, || true, false, true, Some("vanilla"))), Some("jei.missing"));
        assert_eq!(key(warning(false, || true, false, false, Some("vanilla"))), Some("vanilla"));
        assert_eq!(key(warning(false, || true, false, false, Some("Paper"))), Some("unavailable"));
    }
    #[test]
    fn a_players_id_as_java_writes_it() {
        assert_eq!(uuid(0x069a_79f4_44e9_4726_a5be_fca9_0e38_aaf5), "069a79f4-44e9-4726-a5be-fca90e38aaf5");
    }
}
