use super::*;
use crate::config::file::pretend::Files;
use crate::config::sorting::{self, Sorting};
use crate::input::{Input, Pressed};
use crate::list::filter::Orders;
use crate::list::keep::{Bookmarks, History};
use crate::load::start;
use crate::testing::*;
use crate::window::tests::{Mine, middle};
use mod_api::ClientModifiers;
use std::sync::MutexGuard;

const WINDOW: [i32; 2] = [427, 240];
const NOWHERE: [f64; 2] = [1.0, 239.0];
const SHIFT: u32 = 1;
const CONTROL: u32 = 2;

/// JEI beside the player's own inventory.
struct Game {
    ui: Ui,
    mouse: [f64; 2],
    held: u32,
    _turn: MutexGuard<'static, ()>,
}
impl Game {
    fn new() -> Self {
        Self::with(|_| {})
    }
    fn with(change: impl FnOnce(&mut config::Config)) -> Self {
        let turn = settings(|config| {
            config.recipes.show_tag_recipes = false;
            change(config);
        });
        crate::link::set_typing(false);
        let started = start(&Player, vec![Arc::new(Mine)], Arc::new(Sorting::in_memory(sorting::recipe_pages, true)));
        started.jei.mod_names().hide_for_tests();
        let jei = started.jei.clone();
        let cx = Context { host: &Player, jei: &jei };
        let files = Files::default();
        let shelf = Shelf { bookmarks: Bookmarks::load(&cx, &files, None), history: History::load(&cx, &files, None) };
        let hidden = HideList::load(&cx, &files);
        let filter = Filter::new(&cx, Orders::test());
        let mut game = Self { ui: Ui::new(&Player, started, filter, shelf, hidden, None), mouse: NOWHERE, held: 0, _turn: turn };
        game.enter("inventory");
        game
    }
    /// Another screen opens.
    fn enter(&mut self, id: &str) {
        self.ui.screen_changed(&Player, false);
        self.look(id);
    }
    fn look(&mut self, id: &str) {
        let screen = Screen { id: id.into(), area: Rect::new(125, 37, 176, 166), window: WINDOW, ..Screen::default() };
        self.run(|ui, cx| {
            ui.look_at(cx, screen);
            ui.update_layers(cx, NOWHERE);
        });
    }
    fn run<T>(&mut self, run: impl FnOnce(&mut Ui, &Context) -> T) -> T {
        let jei = self.ui.started.jei.clone();
        run(&mut self.ui, &Context { host: &Player, jei: &jei })
    }
    fn input(&self, pressed: Pressed) -> Input {
        Input { pressed, modifiers: ClientModifiers::new(self.held), mouse: self.mouse }
    }
    /// True: it isn't for the game's screen.
    fn key(&mut self, key: &str) -> bool {
        let key = format!("key.keyboard.{key}");
        let input = self.input(Pressed::Key(key.clone()));
        let taken = self.run(|ui, cx| ui.key(cx, &input));
        self.ui.key_released(&key);
        taken
    }
    fn down(&mut self, button: i32) -> bool {
        let input = self.input(Pressed::Mouse(button));
        self.run(|ui, cx| ui.press(cx, &input))
    }
    fn up(&mut self, button: i32) -> bool {
        let input = self.input(Pressed::Mouse(button));
        self.run(|ui, cx| ui.release(cx, &input))
    }
    fn click(&mut self, button: i32) -> bool {
        let down = self.down(button);
        assert_eq!(self.up(button), down, "a click is for one of the two");
        down
    }
    fn write(&mut self, words: &str) -> bool {
        words.chars().all(|letter| self.ui.typed(&Player, letter))
    }
    fn hold(&mut self, held: u32) -> &mut Self {
        self.held = held;
        self
    }
    fn over(&mut self, list: List, name: &str) -> &mut Self {
        self.mouse = middle(self.ui.sides.list(list).slots().iter().find(|slot| slot.element.as_ref().is_some_and(|element| read(&element.ingredient) == name)).expect("it shows").area);
        self
    }
    fn over_search(&mut self) -> &mut Self {
        let mut at = (0..WINDOW[1]).flat_map(|y| (0..WINDOW[0]).map(move |x| [f64::from(x), f64::from(y)]));
        self.mouse = at.find(|at| self.ui.sides.search.is_over(*at)).expect("a search box");
        self
    }
    fn away(&mut self) -> &mut Self {
        self.mouse = NOWHERE;
        self
    }
    fn names(&self, list: List) -> Vec<&'static str> {
        self.ui.sides.list(list).slots().iter().filter_map(|slot| slot.element.as_ref()).map(|element| read(&element.ingredient)).collect()
    }
    fn searches(&self) -> bool {
        self.ui.is_typing(&Player)
    }
    fn draw(&mut self) -> Canvas {
        let mut canvas = Canvas::new(WINDOW);
        let mouse = self.mouse;
        self.run(|ui, cx| ui.update_layers(cx, mouse));
        self.ui.draw_background(&Player, &mut canvas);
        if self.ui.covers() {
            self.ui.draw_window(&Player, &mut canvas, mouse);
        }
        self.ui.draw_foreground(&Player, &mut canvas, mouse);
        self.run(|_, cx| crate::gui::tooltip::draw_last(cx, &mut canvas));
        assert!(canvas.is_tidy());
        canvas
    }
}

#[test]
fn a_click_shows_how_it_is_made() {
    let mut game = Game::new();
    game.over(List::Items, "bronze");
    assert!(game.down(0));
    assert!(!game.ui.covers(), "only when the button is let go");
    assert!(game.up(0) && game.ui.covers());
    assert!(game.draw().find("Alloys").is_some());
    assert!(game.key("e"), "nothing gets to the screen below");
    assert!(game.key("escape") && !game.ui.covers());
    assert!(!game.key("escape"), "the next one closes the inventory");
    // Letting go somewhere else is no click.
    game.over(List::Items, "bronze").down(0);
    game.over(List::Items, "tin").up(0);
    assert!(!game.ui.covers());
}
#[test]
fn the_keys_for_making_and_using() {
    let mut game = Game::new();
    assert!(!game.key("r"), "nothing is below the mouse");
    assert!(game.over(List::Items, "bronze").key("r") && game.ui.covers());
    let recipes = game.draw();
    assert!(recipes.find("Alloys").is_some());
    game.away().key("escape");
    assert!(game.over(List::Items, "oven").key("u") && game.ui.covers(), "an oven is for its recipes");
    game.enter("inventory");
    assert!(!game.ui.covers(), "another screen closes it");
    game.over(List::Items, "bronze").click(1);
    assert!(game.ui.covers());
}
#[test]
fn a_look_up_without_a_screen_opens_one() {
    let mut game = Game::new();
    game.ui.screen_changed(&Player, false);
    game.ui.started.jei.show(Focus::new(Role::Output, word("bronze")));
    game.run(|ui, cx| ui.act(cx));
    assert!(game.ui.covers());
    assert!(matches!(game.ui.take_deeds()[..], [Deed::OpenWindow]));
    game.ui.screen_changed(&Player, true);
    game.look("mod");
    assert!(game.ui.covers(), "it is JEI's own screen that opened");
    game.key("escape");
    assert!(matches!(game.ui.take_deeds()[..], [Deed::CloseWindow]));
}
#[test]
fn typing_a_search() {
    let mut game = Game::new();
    assert!(!game.write("a"), "letters are for the screen");
    assert!(game.hold(CONTROL).key("f") && game.searches());
    game.hold(0);
    assert!(game.key("e"), "the inventory stays open");
    assert!(game.write("bro"));
    game.look("inventory");
    assert_eq!(game.names(List::Items), ["bronze"]);
    game.run(|ui, _| ui.sides.search.dismiss());
    assert!(game.key("escape") && !game.searches());
    assert!(!game.key("e"));
    game.over_search().click(1);
    assert!(game.searches() && game.ui.sides.search.text().is_empty(), "the right button empties it");
    assert!(!game.away().click(0) && !game.searches(), "a click beside it leaves it");
    game.over_search().click(0);
    assert!(game.searches());
}
#[test]
fn from_the_search_to_the_list() {
    let mut game = Game::new();
    game.hold(CONTROL).key("f");
    game.hold(0).key("enter");
    assert!(!game.searches());
    let focused = |game: &Game| game.ui.sides.list(List::Items).focused().and_then(|slot| slot.element.as_ref()).map(|element| read(&element.ingredient));
    let first = focused(&game).expect("the keyboard is on the first one");
    game.key("right");
    let second = focused(&game).unwrap();
    assert_ne!(first, second);
    assert!(!game.write("x") || focused(&game).is_some());
    game.key("left");
    while focused(&game) != Some("bronze") {
        assert!(game.key("right"));
    }
    assert!(game.key("enter") && game.ui.covers());
    game.key("escape");
    assert_eq!(focused(&game), Some("bronze"), "the keyboard is back where it was");
}
#[test]
fn bookmarks_come_and_go() {
    let mut game = Game::new();
    game.over(List::Items, "tin").key("a");
    assert_eq!(game.names(List::Bookmarks), ["tin"]);
    assert_eq!(game.ui.shelf.bookmarks.all().len(), 1);
    game.over(List::Items, "tin").key("a");
    assert_eq!(game.ui.shelf.bookmarks.all().len(), 1, "a second time does nothing");
    game.over(List::Bookmarks, "tin").key("a");
    assert!(game.ui.shelf.bookmarks.is_empty());
}
#[test]
fn everything_can_be_switched_off() {
    let mut game = Game::new();
    assert!(game.hold(CONTROL).key("o"));
    assert!(game.names(List::Items).is_empty() || !game.ui.sides.shows(&Player, List::Items));
    game.hold(0);
    assert!(!game.key("r"));
    game.hold(CONTROL).key("o");
    assert!(game.ui.sides.shows(&Player, List::Items));
}
#[test]
fn hiding_in_edit_mode() {
    let mut game = Game::new();
    game.hold(CONTROL).over(List::Items, "tin").click(0);
    assert!(game.names(List::Items).contains(&"tin"), "not outside edit mode");
    game.run(|ui, cx| ui.toggle_edit(cx));
    game.look("inventory");
    // Writing the list needs the game's folder, so only the choice is looked at.
    let input = Input { pressed: Pressed::Mouse(0), modifiers: ClientModifiers::new(CONTROL), mouse: game.mouse };
    let act = game.run(|ui, cx| ui.resolve(cx, &input));
    assert!(press::hides(&act.expect("something")));
}
#[test]
fn what_is_held_ends_when_the_screen_changes() {
    let mut game = Game::new();
    game.over(List::Items, "bronze").down(0);
    game.enter("inventory");
    assert!(!game.up(0) && !game.ui.covers());
}
#[test]
fn a_box_of_the_screen_goes_first() {
    let mut game = Game::new();
    crate::link::set_typing(true);
    assert!(game.ui.types_elsewhere(&Player));
    game.hold(CONTROL).key("f");
    assert!(!game.ui.types_elsewhere(&Player), "JEI's own box has the keyboard now");
    crate::link::set_typing(false);
}
/// `PinnedTooltipManagerTest`, with the keys as they are at first.
#[test]
fn a_tooltip_that_stays_lets_its_key_be_held() {
    let mut game = Game::new();
    let shift_r = Input { pressed: Pressed::Key("key.keyboard.r".into()), modifiers: ClientModifiers::new(SHIFT), mouse: NOWHERE };
    let shift_click = Input { pressed: Pressed::Mouse(0), ..shift_r.clone() };
    let matches = |game: &mut Game, input: &Input| game.run(|ui, cx| {
        cx.jei.set_pause_key(PauseKey { name: None, down: true });
        ui.matches(cx, input, &[Key::ShowRecipe, Key::ShowRecipe2])
    });
    assert!(!matches(&mut game, &shift_r));
    assert!(!game.ui.is_pinned());
    game.ui.window.pin_for_tests(vec![word("tin"), word("zinc")]);
    assert!(game.ui.is_pinned());
    assert!(matches(&mut game, &shift_r));
    assert!(!matches(&mut game, &shift_click), "the mouse stays strict");
}
/// `IngredientFocusSourceTest`: only what lies on top is asked.
#[test]
fn the_window_covers_the_screen() {
    let mut game = Game::new();
    game.mouse = [213.0, 120.0];
    let over = game.mouse;
    assert_eq!(game.ui.area_under(&Player, over), Some(press::Area::Container));
    let away = game.mouse;
    game.over(List::Items, "bronze").key("r");
    assert_eq!(game.ui.area_under(&Player, away), Some(press::Area::Recipes));
}
/// What `IIngredientFilter`, `IIngredientListOverlay`, `IBookmarkOverlay` and `IBookmarkManager` offer.
#[test]
fn other_mods_see_the_lists() {
    let mut game = Game::new();
    let jei = game.ui.started.jei.clone();
    let cx = Context { host: &Player, jei: &jei };
    let frame = |game: &mut Game| {
        let mouse = game.mouse;
        game.run(|ui, cx| ui.act_on_lists(cx));
        game.look("inventory");
        game.run(|ui, cx| ui.tell(cx, Some(mouse)));
    };
    frame(&mut game);
    assert!(jei.overlay_for_ui().filtered().is_empty(), "nobody asked yet");
    let lists = jei.overlay();
    frame(&mut game);
    let words = |all: &[TypedIngredient]| all.iter().map(read).collect::<Vec<_>>();
    assert!(lists.is_list_shown() && !lists.has_keyboard_focus());
    assert_eq!(words(&lists.visible()), game.names(List::Items));
    game.over(List::Items, "tin");
    frame(&mut game);
    assert_eq!(lists.under_mouse().as_ref().map(read), Some("tin"));
    lists.set_filter_text("bronze");
    assert_eq!(lists.filter_text(), "bronze");
    frame(&mut game);
    assert_eq!((words(&lists.filtered()), lists.filter_text()), (vec!["bronze"], "bronze".to_owned()));
    lists.set_filter_text("");
    // Bookmarks can be read back at once.
    assert!(lists.add_bookmark(&cx, &word("tin")) && !lists.add_bookmark(&cx, &word("tin")));
    assert!(lists.is_bookmarked(&cx, &word("tin")) && game.ui.shelf.bookmarks.is_empty());
    frame(&mut game);
    assert_eq!(game.names(List::Bookmarks), ["tin"]);
    game.over(List::Bookmarks, "tin");
    frame(&mut game);
    assert_eq!(lists.bookmark_under_mouse().as_ref().map(read), Some("tin"));
    assert!(lists.remove_bookmark(&cx, &word("tin")) && !lists.remove_bookmark(&cx, &word("tin")));
    frame(&mut game);
    assert!(game.ui.shelf.bookmarks.is_empty());
    // A recipe that is on the screen.
    game.over(List::Items, "bronze").key("r");
    let shown = game.run(|ui, cx| {
        let page = cx.jei.recipes().categories(cx, &[], &Focus::new(Role::Output, word("bronze")).into(), false)[0].uid();
        let recipe = cx.jei.recipes().lookup_any(cx, &page, &Focus::new(Role::Output, word("bronze")).into(), false)[0].clone();
        assert!(ui.window.is_open());
        (page, recipe)
    });
    let kept = lists.add_recipe_bookmark(&cx, &shown.0, &shown.1);
    assert_eq!(kept, lists.is_recipe_bookmarked(&cx, &shown.0, &shown.1));
    assert_eq!(kept, lists.remove_recipe_bookmark(&cx, &shown.0, &shown.1));
    game.run(|ui, cx| ui.tell(cx, None));
    assert!(!lists.is_list_shown() && lists.visible().is_empty());
}
