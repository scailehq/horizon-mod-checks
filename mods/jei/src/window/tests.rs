use super::*;
use crate::config::file::pretend::Files;
use crate::config::sorting::{self, Sorting};
use crate::config::RecipeNavigationMode;
use crate::jei::PauseKey;
use crate::list::keep::{Bookmarks, History};
use crate::transfer::Transfers;
use crate::load::{Started, start};
use crate::testing::*;
use std::sync::Mutex;

/// Two things that make one, on a page of 100 by 30. A recipe with "bad" crashes when it is drawn.
struct Alloys;
pub type Alloy = (&'static str, &'static str, &'static str);
pub fn alloys() -> RecipeType<Alloy> {
    RecipeType::new(Identifier::parse("mine:alloy").unwrap())
}
impl RecipeCategory for Alloys {
    type Recipe = Alloy;
    fn recipe_type(&self) -> RecipeType<Alloy> {
        alloys()
    }
    fn title(&self) -> Text {
        Text::literal("Alloys")
    }
    fn width(&self) -> i32 {
        100
    }
    fn height(&self) -> i32 {
        30
    }
    fn icon(&self) -> Option<Picture> {
        None
    }
    fn set_recipe(&self, _: &Context, builder: &mut LayoutBuilder, (id, from, to): &Alloy, _: &FocusGroup) {
        builder.input(1, 1).add(word(from));
        if *id == "many" {
            builder.input(21, 1).add_all(["copper", "tin", "zinc"].map(word));
        }
        builder.output(60, 1).add(word(to));
    }
    fn draw(&self, _: &Context, _: &mut dyn DrawContext, (_, from, _): &Alloy, _: &[RecipeSlot], _: [f64; 2]) {
        assert!(*from != "bad", "bad recipe");
    }
    fn identifier(&self, (id, ..): &Alloy) -> Option<Identifier> {
        Identifier::parse(&format!("mine:{id}")).ok()
    }
}
struct Melts;
fn melts() -> RecipeType<&'static str> {
    RecipeType::new(Identifier::parse("mine:melt").unwrap())
}
impl RecipeCategory for Melts {
    type Recipe = &'static str;
    fn recipe_type(&self) -> RecipeType<&'static str> {
        melts()
    }
    fn title(&self) -> Text {
        Text::literal("Melting things down until nothing is left of them")
    }
    fn width(&self) -> i32 {
        80
    }
    fn height(&self) -> i32 {
        20
    }
    fn icon(&self) -> Option<Picture> {
        None
    }
    fn set_recipe(&self, _: &Context, builder: &mut LayoutBuilder, from: &&'static str, _: &FocusGroup) {
        builder.input(1, 1).add(word(from));
    }
}
pub struct Mine;
impl Plugin for Mine {
    fn uid(&self) -> Identifier {
        Identifier::parse("mine:jei").unwrap()
    }
    fn register_ingredients(&self, cx: &Context, ingredients: &mut IngredientRegistration) {
        ingredients.register(cx, ["copper", "tin", "zinc", "bronze", "bad", "oven", "unknown"].map(word).into(), Words, Words);
    }
    fn register_categories(&self, _: &Context, categories: &mut Categories) {
        categories.add(Alloys);
        categories.add(Melts);
    }
    fn register_crafting_stations(&self, _: &Context, stations: &mut Stations_) {
        stations.add(&[alloys().uid()], word("oven"));
    }
    fn register_transfer_handlers(&self, _: &Context, transfers: &mut Transfers) {
        transfers.add(Bench, alloys().uid().clone());
    }
    fn register_recipes(&self, cx: &Context, recipes: &mut RecipeRegistration) {
        let many = ["r1", "r2", "r3", "r4", "r5", "r6", "r7", "r8", "r9", "r10", "r11", "r12"].map(|id| (id, "copper", "bronze"));
        recipes.add(cx, &alloys(), many);
        recipes.add(cx, &alloys(), [("many", "zinc", "tin"), ("broken", "bad", "unknown")]);
        recipes.add(cx, &melts(), ["copper", "bronze"]);
    }
}
use crate::api::Stations as Stations_;

/// Only r7 and r9 can be made there. For "many" one of two is missing.
struct Bench;
static MOVED: Mutex<Vec<(&'static str, bool)>> = Mutex::new(Vec::new());
pub fn bench() -> MenuKind {
    MenuKind::of("mine:bench")
}
impl TransferHandler for Bench {
    fn menu(&self) -> MenuKind {
        bench()
    }
    fn transfer(&self, _: &Context, transfer: &Transfer, act: bool) -> TransferResult {
        let (id, ..) = *transfer.recipe::<Alloy>().unwrap();
        let inputs = transfer.slots_of(Role::Input);
        match id {
            "r7" | "r9" if act => MOVED.lock().unwrap().push((id, transfer.max)),
            "r7" | "r9" => {}
            _ => return Err(missing_error(Text::literal("nothing there"), &inputs[..1])),
        }
        Ok(())
    }
}

const SCREEN: [i32; 2] = [427, 240];

struct Game {
    started: Started,
    shelf: Shelf,
    window: RecipesWindow,
    menu: Option<Menu>,
}
impl Game {
    fn new() -> Self {
        let started = start(&Player, vec![Arc::new(Mine)], Arc::new(Sorting::in_memory(sorting::recipe_pages, true)));
        started.jei.mod_names().hide_for_tests();
        let files = Files::default();
        let cx = Context { host: &Player, jei: &started.jei };
        let shelf = Shelf { bookmarks: Bookmarks::load(&cx, &files, None), history: History::load(&cx, &files, None) };
        Self { started, shelf, window: RecipesWindow::default(), menu: None }
    }
    fn with<T>(&mut self, run: impl FnOnce(&mut RecipesWindow, &mut Around) -> T) -> T {
        let cx = Context { host: &Player, jei: &self.started.jei };
        run(&mut self.window, &mut Around { cx: &cx, screen: SCREEN, menu: self.menu.as_ref(), kind: self.menu.as_ref().map(|menu| &menu.kind), buttons: &[], shelf: &mut self.shelf })
    }
    fn show(&mut self, role: Role, name: &'static str) -> bool {
        self.with(|window, around| window.show(around, &Focus::new(role, word(name)).into()))
    }
    fn draw(&mut self, mouse: [f64; 2]) -> Canvas {
        let mut canvas = Canvas::new(SCREEN);
        self.with(|window, around| {
            window.draw(around, &mut canvas, mouse);
            window.draw_pinned(around.cx, &mut canvas, mouse);
            crate::gui::tooltip::draw_last(around.cx, &mut canvas);
        });
        assert!(canvas.is_tidy());
        canvas
    }
    fn input(mouse: [f64; 2], button: i32) -> Input {
        Input { pressed: Pressed::Mouse(button), modifiers: ClientModifiers::default(), mouse }
    }
    fn click(&mut self, mouse: [f64; 2]) -> After {
        self.with(|window, around| {
            let input = Self::input(mouse, 0);
            let Some(grip) = window.press(around, &input) else { panic!("nothing at {mouse:?}") };
            window.release(around, grip, &input)
        })
    }
    fn key(&mut self, key: &str, modifiers: u32) -> After {
        self.with(|window, around| {
            let input = Input { pressed: Pressed::Key(key.into()), modifiers: ClientModifiers::new(modifiers), mouse: [0.0; 2] };
            let command = window.command(around.cx, &input).expect("a command");
            window.release(around, Grip::Command(command), &input)
        })
    }
    fn page(&self) -> String {
        self.window.logic.page().unwrap().uid().to_string()
    }
    fn shown(&mut self) -> Vec<String> {
        let mut all = Vec::new();
        self.window.each(|shown| all.push(shown.layout.category().identifier(shown.layout.recipe()).map_or("-".into(), |id| id.path().to_owned())));
        all
    }
    fn history(&self) -> usize {
        self.shelf.history.elements().len()
    }
}
pub fn middle(area: Rect) -> [f64; 2] {
    [f64::from(area.x + area.w / 2), f64::from(area.y + area.h / 2)]
}
fn quiet(change: impl FnOnce(&mut config::Config)) -> std::sync::MutexGuard<'static, ()> {
    settings(|config| {
        config.recipes.show_tag_recipes = false;
        change(config);
    })
}

#[test]
fn small_screens_still_have_room() {
    for centered in [false, true] {
        assert_eq!(height(200, centered, 350), (175, 0));
    }
    assert_eq!(height(500, false, 350), (350, 92));
    assert_eq!(height(500, true, 350), (350, 74));
}

#[test]
fn looks_up_and_turns_pages() {
    let _turn = quiet(|_| {});
    let mut game = Game::new();
    assert!(!game.show(Role::Output, "oven"));
    assert!(!game.window.is_open());
    assert_eq!(game.history(), 1, "also what has no recipes is remembered");
    assert!(game.show(Role::Output, "bronze"));
    assert_eq!(game.page(), "mine:alloy");
    assert_eq!(game.window.ideal, Rect::new(114, 45, 198, 182));
    let canvas = game.draw([0.0; 2]);
    assert!(canvas.find("Alloys").is_some() && canvas.find("1/4").is_some(), "{:?}", canvas.words);
    assert_eq!(game.shown(), ["r1", "r2", "r3"]);
    game.click(middle(game.window.arrows[NEXT_PAGE].area));
    assert_eq!(game.shown(), ["r4", "r5", "r6"]);
    for _ in 0..3 {
        game.key("key.keyboard.page.down", 0);
    }
    assert_eq!(game.shown(), ["r1", "r2", "r3"], "after the last page comes the first");
    let over = middle(game.window.area);
    assert!(game.with(|window, around| window.scroll(around, over, [0.0, 1.0], false)));
    assert_eq!(game.window.words, "4/4");
    // Nobody presses an arrow by letting go beside it.
    let arrow = middle(game.window.arrows[NEXT_PAGE].area);
    game.with(|window, around| {
        let grip = window.press(around, &Game::input(arrow, 0)).unwrap();
        window.release(around, grip, &Game::input([0.0; 2], 0));
    });
    assert_eq!(game.window.words, "4/4");
}

#[test]
fn goes_through_page_names_and_back() {
    let _turn = quiet(|_| {});
    let mut game = Game::new();
    game.show(Role::Input, "copper");
    let first = game.page();
    game.key("key.keyboard.page.down", 1);
    assert_ne!(game.page(), first);
    game.with(|window, around| window.scroll(around, middle(Rect::new(200, 100, 2, 2)), [0.0, -1.0], true));
    assert_eq!(game.page(), first);
    let other = game.window.tabs.under([f64::from(game.window.ideal.x + 2 + 30), f64::from(game.window.ideal.y - 10)]);
    assert_eq!(other, Some(1));
    game.click([f64::from(game.window.ideal.x + 2 + 30), f64::from(game.window.ideal.y - 10)]);
    assert_ne!(game.page(), first);
    let second = game.page();
    game.show(Role::Output, "bronze");
    game.key("key.keyboard.backspace", 0);
    assert_eq!(game.page(), second, "back to the tab that was open");
    game.show(Role::Output, "bronze");
    let second = game.page();
    let title = middle(game.window.title.area);
    let before = game.window.logic.pages().len();
    game.click(title);
    assert!(game.window.logic.pages().len() > before);
    assert_eq!(game.page(), second);
    assert!(game.key("key.keyboard.escape", 0).closed);
    assert!(!game.window.is_open());
}

#[test]
fn long_names_are_cut() {
    let _turn = quiet(|_| {});
    let mut game = Game::new();
    game.with(|window, around| window.show_pages(around, &[melts().uid().clone()]));
    let title = &game.window.title;
    assert!(title.whole.is_some());
    assert!(title.area.w <= 198 - 12 - 2 * (13 + 14));
    let at = middle(title.area);
    let words = game.draw(at).words;
    assert!(words.iter().filter(|(words, _)| words.starts_with("Melting things")).count() == 2, "{words:?}");
}

#[test]
fn scrolls_instead_of_turning_pages() {
    let _turn = quiet(|config| config.recipes.navigation_mode = RecipeNavigationMode::Scrolling);
    let mut game = Game::new();
    game.show(Role::Output, "bronze");
    assert!(game.window.viewport.is_some());
    assert_eq!(game.window.header, 9 + 6 + 2);
    let over = middle(game.window.area);
    game.with(|window, around| window.scroll(around, over, [0.0, -1.0], false));
    let scrolled = game.window.logic.scroll();
    assert_eq!(scrolled.recipe_y(0), 4 - config::get().input.smooth_scroll_rate);
    let bar = game.window.bar.area;
    game.with(|window, around| {
        let grip = window.press(around, &Game::input([f64::from(bar.x + 5), f64::from(bar.y + 5)], 0)).unwrap();
        assert_eq!(grip, Grip::Bar);
        window.drag(around, grip, [f64::from(bar.x), 1000.0], 0, ClientModifiers::default(), [0.0, 0.0]);
        window.release(around, grip, &Game::input([0.0; 2], 0));
    });
    assert_eq!(game.window.logic.scroll().offset(), 1.0);
    assert_eq!(game.shown().last().unwrap(), "r12");
    game.draw(over);
    // The same recipes stay in sight when the player wants pages again.
    let first = game.shown()[0].clone();
    config::change(|config| config.recipes.navigation_mode = RecipeNavigationMode::Paged);
    game.draw(over);
    assert!(game.shown().contains(&first));
}

#[test]
fn a_recipe_that_crashes_says_so() {
    let _turn = quiet(|_| {});
    let mut game = Game::new();
    assert!(game.show(Role::Output, "unknown"));
    let canvas = game.draw([0.0; 2]);
    assert!(canvas.find("Alloys").is_some());
    game.window.each(|shown| assert!(shown.bookmark().is_none()));
    let canvas = game.draw(middle(game.window.area));
    assert!(canvas.find("ory.recipe.cr-").is_some(), "its page is drawn again, so the words never come: {:?}", canvas.words);
}

#[test]
fn bookmarks_a_recipe_and_puts_it_first() {
    let _turn = quiet(|_| {});
    let mut game = Game::new();
    game.show(Role::Output, "bronze");
    let button = game.window.recipe(2).unwrap().button_area(1);
    game.click(middle(button));
    assert_eq!(game.shelf.bookmarks.all().len(), 1);
    assert!(game.draw(middle(button)).find("jei.tooltip.bookmarks.recipe.remove").is_some());
    game.show(Role::Output, "bronze");
    assert_eq!(game.shown()[0], "r3");
    // Turning the order off puts the player at the first page of the usual order.
    let option = Rect::new(game.window.options.area.x + 6, game.window.options.area.y + 6, 16, 16);
    game.click(middle(option));
    assert!(!config::get().recipes.sort_bookmarks);
    assert_eq!(game.shown()[0], "r1");
    let bookmark = Element::bookmarked(game.shelf.bookmarks.all()[0].clone());
    assert!(game.with(|window, around| window.show_element(around, &bookmark, &[Role::Input])));
    assert_eq!(game.shown(), ["r3"]);
    assert_eq!(game.history(), 2, "the ingredient, and then the recipe itself");
}

#[test]
fn a_held_key_keeps_the_tooltip() {
    let _turn = quiet(|_| {});
    let mut game = Game::new();
    game.show(Role::Output, "tin");
    let slot = {
        let layout = &game.window.recipe(0).unwrap().layout;
        middle(layout.slots()[1].rect().offset(layout.area().x, layout.area().y))
    };
    game.started.jei.set_pause_key(PauseKey { name: None, down: true });
    game.draw(slot);
    game.draw(slot);
    assert!(game.window.has_pinned());
    let area = game.window.pinned.as_ref().unwrap();
    assert!(!area.is_over(slot));
    // The second one in the grid.
    let mut found = None;
    for y in 0..240 {
        for x in 0..427 {
            if game.window.pinned.as_ref().unwrap().grid().ingredient_under([f64::from(x), f64::from(y)]).is_some_and(|(i, _)| i == 1) {
                found.get_or_insert([f64::from(x + 3), f64::from(y + 3)]);
            }
        }
    }
    let tin = found.unwrap();
    game.draw(tin);
    assert!(game.window.is_over_pinned(tin));
    game.with(|window, around| {
        let (spot, element) = window.element_under(around.cx, tin).unwrap();
        assert_eq!((spot, read(&element.ingredient)), (Spot::Pinned(1), "tin"));
        assert!(window.scroll_pinned([0.0, 1.0]));
        let zinc = [tin[0] + 18.0, tin[1]];
        let grip = window.press_pinned(around.cx, &Game::input(zinc, 1)).unwrap();
        window.release(around, grip, &Game::input(zinc, 1));
    });
    assert_eq!(game.shown(), ["many"], "what zinc is for");
    game.draw(slot);
    game.started.jei.set_pause_key(PauseKey::default());
    game.draw(slot);
    assert!(!game.window.has_pinned());
}

#[test]
fn stations_are_beside_it_and_can_be_looked_up() {
    let _turn = quiet(|_| {});
    let mut game = Game::new();
    game.show(Role::CraftingStation, "oven");
    assert_eq!(game.window.logic.pages().len(), 1);
    let slot = middle(game.window.stations.slots[0].rect());
    let canvas = game.draw(slot);
    assert!(canvas.find("oven").is_some());
    let element = game.with(|window, around| window.element_under(around.cx, slot)).unwrap();
    assert_eq!((element.0, read(&element.1.ingredient)), (Spot::Station(0), "oven"));
    assert!(game.window.is_over(slot));
    assert_eq!(game.window.whole_area().x, game.window.area.x - 22);
}

#[test]
fn another_size_is_kept() {
    let _turn = quiet(|_| {});
    let mut game = Game::new();
    game.show(Role::Output, "bronze");
    let area = game.window.area;
    let edge = [f64::from(area.right() - 2), f64::from(area.y + 100)];
    assert_eq!(game.draw(edge).cursor, Some(mod_api::CursorShape::ResizeEw));
    game.with(|window, around| {
        let grip = window.press(around, &Game::input(edge, 0)).unwrap();
        assert_eq!(grip, Grip::Edge);
        window.drag(around, grip, [edge[0] + 30.0, edge[1] + 50.0], 0, ClientModifiers::default(), [30.0, 50.0]);
        window.release(around, grip, &Game::input(edge, 0));
    });
    assert_eq!(config::get().recipes.gui_width, 198 + 60);
    assert_eq!(config::get().recipes.gui_height, 350, "only the side that was moved");
    assert_eq!(game.window.area, Rect::new((427 - 258) / 2, area.y, 258, area.h));
}

#[test]
fn the_id_goes_on_the_clipboard() {
    let _turn = quiet(|_| {});
    let mut game = Game::new();
    game.show(Role::Output, "tin");
    let cx = Context { host: &Player, jei: &game.started.jei };
    let menu = Making { cx: &cx, menu: None, buttons: &[], bookmarks: &game.shelf.bookmarks };
    let window = &mut RecipesWindow::default();
    window.logic.show(&cx, &Focus::new(Role::Output, word("tin")).into(), None);
    window.range = window.logic.fill(&menu, [180, 150]);
    let did = window.recipe(0).unwrap().release(&menu, Hold::Copy, &Input { pressed: Pressed::Key("key.keyboard.c".into()), modifiers: ClientModifiers::default(), mouse: [0.0; 2] }, true);
    let Did::Say(words) = did else { panic!() };
    let ids = window.recipe(0).unwrap().layout.source_recipe_ids().to_vec();
    match &ids[..] {
        [] => assert_eq!(words, Text::translate("jei.message.copy.recipe.id.failure", vec![])),
        _ => assert_eq!(clipboard(), ids[0].to_string()),
    }
}

#[test]
fn what_can_be_made_comes_first_and_is_moved() {
    let _turn = quiet(|_| {});
    let mut game = Game::new();
    game.show(Role::Output, "bronze");
    game.window.each(|shown| assert_eq!(shown.width(), 108 + 2 + 13, "only the button for bookmarks: nothing is open"));
    game.key("key.keyboard.escape", 0);
    game.menu = Some(Menu { kind: bench(), handle: None, slots: Vec::new() });
    game.show(Role::Input, "copper");
    assert_eq!(game.page(), "mine:alloy", "the page that the bench can use");
    assert_eq!(game.shown(), ["r7", "r9", "many"], "half of the last one is there, and nothing of the others");
    // The third one can't be made: the button is there, but does nothing.
    let off = middle(game.window.recipe(2).unwrap().button_area(0));
    assert!(game.draw(off).find("nothing there").is_some());
    let on_button = game.with(|window, around| window.press(around, &Game::input(off, 0)));
    assert_eq!(on_button, None);
    let on = middle(game.window.recipe(1).unwrap().button_area(0));
    assert!(game.draw(on).find("jei.tooltip.transfer").is_some());
    let mut input = Game::input(on, 0);
    input.modifiers = ClientModifiers::new(1);
    let after = game.with(|window, around| {
        let grip = window.press(around, &input).unwrap();
        window.release(around, grip, &input)
    });
    assert!(after.closed && !game.window.is_open());
    assert_eq!(*MOVED.lock().unwrap(), [("r9", true)]);
}
