use super::*;
use crate::config::SearchBarPosition;
use crate::config::file::pretend::Files;
use crate::config::sorting::{self, Sorting};
use crate::input::Pressed;
use crate::list::filter::Orders;
use crate::list::keep::{Bookmarks, History};
use crate::list::element::Bookmark;
use crate::list::preview::{self, Pinned, Previews};
use crate::load::{Started, start};
use crate::testing::*;
use crate::window::tests::{Alloy, Mine, alloys, bench, middle};
use mod_api::ClientModifiers;

const WINDOW: [i32; 2] = [427, 240];
const NAMES: [&str; 5] = ["copper", "tin", "zinc", "bronze", "oven"];

fn gui(x: i32, y: i32, w: i32, h: i32, window: [i32; 2]) -> GuiProperties {
    GuiProperties { area: Rect::new(x, y, w, h), window }
}
fn usual() -> GuiProperties {
    gui(125, 37, 176, 166, WINDOW)
}

struct Game {
    started: Started,
    shelf: Shelf,
    filter: Filter,
    sides: Sides,
    previews: Previews,
    pinned: Option<Pinned>,
    gui: Option<GuiProperties>,
    hand: Hand,
    menu: Option<Menu>,
}
impl Game {
    fn new() -> Self {
        let started = start(&Player, vec![Arc::new(Mine)], Arc::new(Sorting::in_memory(sorting::recipe_pages, true)));
        started.jei.mod_names().hide_for_tests();
        let files = Files::default();
        let cx = Context { host: &Player, jei: &started.jei };
        let shelf = Shelf { bookmarks: Bookmarks::load(&cx, &files, None), history: History::load(&cx, &files, None) };
        let filter = Filter::new(&cx, Orders::test());
        let mut game = Self { shelf, filter, sides: Sides::default(), previews: Previews::default(), pinned: None, gui: Some(usual()), hand: Hand::default(), menu: None, started };
        game.update();
        game
    }
    fn update(&mut self) {
        let cx = Context { host: &Player, jei: &self.started.jei };
        self.sides.update(&cx, self.gui, vec![], &mut self.filter, &self.shelf);
    }
    fn keep(&mut self, names: &[&'static str]) {
        let cx = Context { host: &Player, jei: &self.started.jei };
        for name in names {
            self.shelf.bookmarks.add(Arc::new(Bookmark::of(&cx, &word(name))));
        }
        self.update();
    }
    fn keep_recipe(&mut self, recipe: Alloy) {
        let cx = Context { host: &Player, jei: &self.started.jei };
        let layout = cx.jei.recipes().layout_or_error(&cx, alloys().uid(), &(Arc::new(recipe) as AnyRecipe), &FocusGroup::EMPTY);
        self.shelf.bookmarks.add(Arc::new(Bookmark::of_layout(&cx, &layout).expect("it has an id")));
        self.update();
    }
    fn draw(&mut self, mouse: [f64; 2]) -> Canvas {
        let cx = Context { host: &Player, jei: &self.started.jei };
        self.sides.update(&cx, self.gui, vec![], &mut self.filter, &self.shelf);
        let mut canvas = Canvas::new(WINDOW);
        let mut tips = Tips { previews: &mut self.previews, menu: self.menu.as_ref() };
        Pinned::update(&mut self.pinned, &cx, &self.sides, &mut tips, mouse);
        self.sides.draw_background(&cx, &mut canvas);
        self.sides.draw(&cx, &mut canvas, mouse, &self.hand, None);
        self.sides.draw_tooltips(&cx, &mut canvas, mouse, &self.hand, &mut tips, self.pinned.is_some());
        if let Some(pinned) = &mut self.pinned {
            pinned.draw(&cx, &mut canvas, &mut tips, mouse);
        }
        crate::gui::tooltip::draw_last(&cx, &mut canvas);
        assert!(canvas.is_tidy());
        canvas
    }
    fn names(&self, list: List) -> Vec<&'static str> {
        self.sides.list(list).slots().iter().filter_map(|slot| slot.element.as_ref()).map(|element| read(&element.ingredient)).collect()
    }
    fn at(&self, list: List, name: &str) -> [f64; 2] {
        middle(self.sides.list(list).slots().iter().find(|slot| slot.element.as_ref().is_some_and(|element| read(&element.ingredient) == name)).expect("it shows").area)
    }
    fn side_under(&self, mouse: [f64; 2]) -> Option<Side> {
        [Side::Right, Side::Left].into_iter().find(|side| self.sides.is_over(&Player, *side, mouse))
    }
    fn click(&mut self, mouse: [f64; 2], button: i32) -> Option<Option<Wish>> {
        let cx = Context { host: &Player, jei: &self.started.jei };
        let input = Input { pressed: Pressed::Mouse(button), modifiers: ClientModifiers::default(), mouse };
        let side = self.side_under(mouse)?;
        let hold = self.sides.press(&cx, side, &input, &self.hand)?;
        Some(self.sides.release(&cx, hold, &input, &self.hand))
    }
    fn take(&mut self, mouse: [f64; 2]) -> bool {
        let cx = Context { host: &Player, jei: &self.started.jei };
        let side = self.side_under(mouse).unwrap();
        self.sides.begin_drag(&cx, &Screen::default(), side, mouse, &self.hand)
    }
    fn drop(&mut self, mouse: [f64; 2]) {
        let cx = Context { host: &Player, jei: &self.started.jei };
        self.sides.drop(&cx, mouse, &mut self.shelf);
        self.update();
    }
}

#[test]
fn what_hangs_on_a_window_takes_room() {
    let one = gui(200, 20, 100, 120, [400, 300]);
    let tab = Rect::new(167, 24, 36, 250);
    assert_eq!(left_area(one, &[tab]), Rect::new(0, 0, 167, 300));
    assert_eq!(left_area(one, &[Rect::new(150, 24, 20, 100)]), Rect::new(0, 0, 200, 300));
    assert_eq!(left_area(one, &[tab, Rect::new(0, 0, 204, 17)]), Rect::new(0, 0, 167, 300));
    let two = gui(72, 37, 176, 166, [320, 240]);
    for (x, y, w, h) in [(0, 0, 85, 17), (0, 221, 85, 17), (0, 0, 85, 51), (0, 187, 85, 51), (40, 0, 35, 37), (40, 203, 35, 37)] {
        assert_eq!(left_area(two, &[Rect::new(x, y, w, h)]), Rect::new(0, 0, 72, 240), "{y} {h}");
    }
}
#[test]
fn the_right_side_leaves_room_for_the_search() {
    let small = gui(50, 20, 100, 50, [200, 100]);
    let list = Rect::new(160, 8, 40, 40);
    let right = Right::new(small, false, None);
    assert_eq!((right.display, right.centered, right.history), (Rect::new(150, 0, 50, 100), false, None));
    assert!(right.list.bottom() < right.display.bottom());
    let [search, config] = right.search(Some(list));
    assert_eq!((search.y, search.h, search.right()), (config.y, config.h, config.x));
    assert_eq!((search.x, config.right()), (160, 200));
    let [search, _] = right.search(None);
    assert!(!search.is_empty() && search.x >= 150);
    assert_eq!(Right::new(gui(20, 20, 176, 50, [200, 100]), false, None).search(None), [Rect::default(); 2]);

    let middle = Right::new(gui(50, 20, 100, 50, [260, 100]), true, None);
    assert!(middle.centered);
    assert_eq!(middle.list, middle.display);
    let [search, config] = middle.search(Some(list));
    assert!(search.x >= 50 && config.right() <= 150 && search.y >= 70);
    // No room below the window.
    assert!(!Right::new(gui(50, 20, 100, 60, [200, 100]), true, None).centered);

    let with = Right::new(gui(50, 20, 100, 50, [220, 240]), false, Some(70));
    assert_eq!(with.history, Some(Rect::new(150, 144, 70, 70)));
    assert!(with.list.bottom() <= 144);
}
#[test]
fn what_was_looked_up_has_its_height() {
    let of = |change: fn(&mut Settings)| {
        let mut settings = Settings::ingredients(&Config::default());
        settings.rows.1 = 3;
        change(&mut settings);
        history_height(&settings)
    };
    use crate::config::{BackgroundStyle, NavigationMode};
    let scrolling = of(|settings| (settings.background, settings.navigation) = (BackgroundStyle::Background, NavigationMode::Scrolling));
    let paged = of(|settings| (settings.background, settings.navigation) = (BackgroundStyle::Background, NavigationMode::Paged));
    assert_eq!((scrolling, paged - scrolling), (54 + 12 + 14, NAVIGATION + INNER));
}
#[test]
fn a_wrong_window_has_no_lists() {
    let _turn = settings(|_| {});
    let mut game = Game::new();
    assert!(game.sides.shows(&Player, List::Items));
    assert!(!game.sides.shows(&Player, List::Bookmarks));
    game.sides.search.set_focused(&Player, true);
    for wrong in [Some(gui(50, 20, 0, 50, [200, 100])), None] {
        game.gui = wrong;
        game.update();
        assert!(!game.sides.gui.is_some() && !game.sides.shows(&Player, List::Items) && !game.sides.search.is_focused());
        assert_eq!(game.draw([400.0, 20.0]).pictures, []);
        game.gui = Some(usual());
        game.update();
        assert!(game.sides.shows(&Player, List::Items));
    }
    // A window as wide as the screen.
    game.gui = Some(gui(0, 0, 427, 240, WINDOW));
    game.update();
    assert!(game.sides.gui.is_some() && !game.sides.shows(&Player, List::Items));
}
#[test]
fn the_lists_can_be_turned_off_and_wait_for_a_search() {
    let _turn = settings(|_| {});
    let mut game = Game::new();
    config::change(|config| config.ingredient_list.overlays = false);
    game.update();
    assert!(!game.sides.shows(&Player, List::Items) && !game.sides.shows_search(&Player));
    config::change(|config| {
        config.ingredient_list.overlays = true;
        config.ingredient_list.hide_when_not_searching = true;
    });
    game.update();
    assert!(!game.sides.shows(&Player, List::Items) && game.sides.shows_search(&Player));
    game.sides.search.set_text("tin");
    game.update();
    assert!(game.sides.shows(&Player, List::Items));
    assert_eq!(game.names(List::Items), ["tin"]);
    // Another mod can search too, and then the box says so.
    game.filter.set_text("zinc");
    game.update();
    assert_eq!((game.sides.search.text(), game.names(List::Items)), ("zinc", vec!["zinc"]));
}
#[test]
fn the_buttons_do_their_work() {
    let _turn = settings(|_| {});
    let mut game = Game::new();
    let config = middle(game.sides.config_button.area);
    assert_eq!(game.click(config, 0), Some(Some(Wish::Settings)));
    assert!(game.draw(config).find("jei.tooltip.config").is_some());
    let bookmarks = middle(game.sides.bookmark_button.area);
    // Nothing is bookmarked, so there is nothing to turn off.
    game.click(bookmarks, 0);
    assert!(game.sides.toggles.bookmarks);
    game.keep(&["tin"]);
    assert!(game.sides.shows(&Player, List::Bookmarks));
    game.click(bookmarks, 0);
    game.update();
    assert!(!game.sides.shows(&Player, List::Bookmarks));
    // A new bookmark shows them again.
    game.keep(&["zinc"]);
    assert_eq!(game.names(List::Bookmarks), ["tin", "zinc"]);
    let history = middle(game.sides.history_button.area);
    assert!(!game.sides.shows(&Player, List::BookmarksHistory));
    game.click(history, 0);
    game.update();
    assert!(config::get().lookups.history && game.sides.shows(&Player, List::BookmarksHistory));
}
#[test]
fn both_sides_show_what_is_in_them() {
    let _turn = settings(|config| config.search.bar_position = SearchBarPosition::Centered);
    let mut game = Game::new();
    game.keep(&["tin", "zinc"]);
    let mut all = game.names(List::Items);
    all.sort_unstable();
    assert_eq!(all.len(), NAMES.len() + 2);
    let mouse = game.at(List::Items, "oven");
    let canvas = game.draw(mouse);
    assert!(canvas.find("oven").is_some());
    let mouse = game.at(List::Bookmarks, "zinc");
    let canvas = game.draw(mouse);
    assert!(canvas.find("zinc").is_some());
    assert_eq!(game.sides.element_under(&Player, Side::Left, mouse).map(|found| found.0), Some(List::Bookmarks));
}
#[test]
fn a_bookmark_is_dragged_to_another_place() {
    let _turn = settings(|_| {});
    let mut game = Game::new();
    game.keep(&NAMES);
    let (from, to) = (game.at(List::Bookmarks, "copper"), game.at(List::Bookmarks, "zinc"));
    assert!(game.take(from));
    // It only moves after a while, or when the mouse went far enough.
    game.draw(from);
    assert_eq!(game.names(List::Bookmarks), NAMES);
    wait(10_000);
    game.draw(to);
    assert!(!game.names(List::Bookmarks).contains(&"copper"));
    game.drop(to);
    assert_eq!(game.names(List::Bookmarks), ["tin", "zinc", "copper", "bronze", "oven"]);
    // Something else came in between.
    let from = game.at(List::Bookmarks, "tin");
    assert!(game.take(from));
    wait(10_000);
    game.draw([200.0, 100.0]);
    let cx = Context { host: &Player, jei: &game.started.jei };
    game.sides.cancel_drag(&cx);
    game.update();
    assert_eq!(game.names(List::Bookmarks), ["tin", "zinc", "copper", "bronze", "oven"]);
}
#[test]
fn a_bookmarked_recipe_shows_itself() {
    let _turn = settings(|config| (config.bookmark_list.preview, config.bookmark_list.hold_shift) = (true, false));
    let mut game = Game::new();
    game.keep_recipe(("r7", "copper", "bronze"));
    game.menu = Some(Menu { kind: bench(), handle: None, slots: Vec::new() });
    let mouse = game.at(List::Bookmarks, "bronze");
    let canvas = game.draw(mouse);
    assert_eq!(canvas.count("jei:gui/sprites/recipe_preview_background_v2"), 1);
    // With the key it stays, and can be clicked.
    let area = canvas.pictures.iter().find(|(name, _)| name == "jei:gui/sprites/recipe_preview_background_v2").unwrap().1;
    game.started.jei.set_pause_key(crate::jei::PauseKey { name: Some(Text::literal("Shift")), down: true });
    game.draw(mouse);
    let pinned = game.pinned.as_ref().expect("it stays");
    let slot = [f64::from(area[0]) + 4.0 + 8.0, f64::from(area[1]) + 4.0 + 8.0];
    let cx = Context { host: &Player, jei: &game.started.jei };
    let (_, element) = pinned.element_under(&cx, slot).expect("its first slot");
    assert_eq!(read(&element.ingredient), "copper");
    let pinned = game.pinned.as_mut().unwrap();
    let input = Input { pressed: Pressed::Mouse(1), modifiers: ClientModifiers::default(), mouse: slot };
    let hold = pinned.press(&cx, &input).unwrap();
    assert_eq!(hold, preview::Hold::Slot(0, false));
    assert!(pinned.release(&cx, None, hold, &input).is_some_and(|(_, make)| !make));
    // Away from it, it still stays. Without the key it goes.
    game.draw([200.0, 100.0]);
    assert!(game.pinned.is_some());
    game.started.jei.set_pause_key(crate::jei::PauseKey { name: Some(Text::literal("Shift")), down: false });
    game.draw(mouse);
    assert!(game.pinned.is_none());
}
#[test]
fn a_line_goes_around_what_is_in_its_way() {
    let line = Rect::new(10, 5, 90, 1);
    assert_eq!(segments(line, &[]), [(10, 100)]);
    assert_eq!(segments(line, &[Rect::new(40, 0, 10, 10), Rect::new(45, 0, 15, 10), Rect::new(0, 0, 12, 10), Rect::new(70, 20, 5, 5)]), [(12, 40), (60, 100)]);
    assert_eq!(segments(line, &[Rect::new(0, 0, 200, 10)]), []);
    assert_eq!(segments(Rect::default(), &[]), []);
}
