//! The rules of books and research, tried without a game.
use crate::api::{self, RecipePage, View};
use crate::game::Game;
use crate::item::BOOK;
use crate::recipes::shown_there;
use crate::json::{Object, Result, Value};
use crate::markdown::Pen;
use crate::model::build::World;
use crate::model::link::{CommandLink, Link, PatchouliLink};
use crate::model::load;
use crate::model::page::{Page, PageKind, Shown, Slot};
use crate::model::problem::Problems;
use crate::model::{Book, Entry, EntryKind, Known, Words};
use crate::research::cost::{Cost, Purse, Taken, plan};
use crate::research::data::Data;
use crate::research::state::{Change, News, State};
use crate::shelf::{Shelf, Shows};
use mod_api::prelude::*;
use mod_api::testing::{FakeHost, with_mods};
use mod_api::text::TextHover;
use mod_api::{Host, Identifier, ItemStack, Text};
use serde_json::json;
use std::sync::Arc;

const ITEMS: [&str; 4] = [BOOK, "minecraft:stone", "minecraft:dirt", "minecraft:shears"];

/// Knows a few things. `lenient` takes every other name for a book.
struct Few<'a> {
    host: &'a FakeHost,
    lenient: bool,
}

impl Few<'_> {
    fn item(&self, id: &str) -> Option<ItemStack> {
        let id = if self.lenient && !ITEMS.contains(&id) { BOOK } else { id };
        self.host.item_key(&Identifier::parse(id).ok()?).map(ItemStack::of)
    }
}

impl Known for Few<'_> {
    fn stack(&self, value: &Value) -> Result<ItemStack> {
        let id = value.as_str().or_else(|| value.get("id")?.as_str()).ok_or("No key id")?;
        self.item(id).ok_or_else(|| format!("Unknown item {id}"))
    }

    fn ingredient(&self, value: &Value) -> Result<Vec<ItemStack>> {
        match value {
            // The one tag there is.
            Value::String(id) if id == "#minecraft:ground" => Ok(ITEMS[1..3].iter().filter_map(|id| self.item(id)).collect()),
            _ if self.lenient => Ok(Vec::new()),
            _ => Err(format!("Not an ingredient: {value}")),
        }
    }

    fn text(&self, value: &Value) -> Result<Text> {
        let key = value.as_str().or_else(|| value.get("translate")?.as_str()).ok_or("Not a text")?;
        Ok(Text::translate(key, Vec::new()))
    }

    fn plain(&self, id: &str) -> Option<ItemStack> {
        self.item(id)
    }

    fn has_mod(&self, id: &str) -> bool {
        id == "there"
    }

    fn page(&self, kind: &str, json: &Object) -> Option<Result<Arc<dyn RecipePage>>> {
        Game(self.host).page(kind, json)
    }
}

impl World for Few<'_> {
    fn recipe(&self, _: &str) -> Option<Arc<Shown>> {
        None
    }

    fn recipe_kind(&self, id: &str) -> Option<String> {
        Some(format!("kind of {id}"))
    }

    fn recipe_on(&self, page: &dyn RecipePage, _: Option<&str>, second: bool) -> Option<Arc<Shown>> {
        shown_there(page, self.host, None, second)
    }

    fn hover_name(&self, _: &ItemStack) -> Text {
        Text::literal("A thing")
    }

    fn entity_name(&self, id: &str) -> Option<String> {
        Some(id.to_owned())
    }

    fn has_multiblock(&self, _: &str) -> bool {
        true
    }

    fn say(&self, text: &Text) -> String {
        text.plain()
    }
}

fn few(lenient: bool, test: impl FnOnce(&Few<'_>)) {
    let mods = [mod_api::ModEntry::new(crate::ID, Box::new(crate::Modonomicon::default()))];
    with_mods(mods.into(), || {
        let mut host = FakeHost::new();
        host.registries.resolve_items(ITEMS.map(|id| Identifier::parse(id).unwrap())).unwrap();
        test(&Few { host: &host, lenient });
    });
}

fn files(all: Value) -> Vec<(String, Value)> {
    let Value::Object(all) = all else { unreachable!() };
    all.into_iter().map(|(name, json)| (format!("a:{name}"), json)).collect()
}

fn with(mut entry: Value, more: Value) -> Value {
    let (Value::Object(entry), Value::Object(more)) = (&mut entry, more) else { unreachable!() };
    entry.extend(more);
    Value::Object(std::mem::take(entry))
}

/// An entry of the category `c`.
fn entry(name: &str, more: Value) -> Value {
    let base = json!({
        "id": format!("a:c/{name}"), "type": "modonomicon:content", "category": "a:c", "x": 0, "y": 0, "name": name,
        "icon": "minecraft:stone"
    });
    with(base, more)
}

fn text_page(id: &str, words: &str) -> Value {
    json!({"type": "modonomicon:text", "id": id, "title": "", "text": words})
}

fn category(more: Value) -> Value {
    with(json!({"name": "C", "icon": "minecraft:stone"}), more)
}

/// The names of an entry's pages.
fn pages(book: &Book, id: &str) -> Vec<String> {
    book.entry(id).unwrap().pages().iter().map(|page| page.id.clone()).collect()
}

fn names(book: &Book, category: &str) -> Vec<String> {
    let mut names = book.category(category).unwrap().entries.clone();
    names.sort();
    names
}

#[test]
fn a_book_is_put_together_from_its_files() {
    few(false, |few| {
        let made = load::load(
            files(json!({
                "b/book": {"name": "B"},
                "b/categories/c": category(json!({})),
                "b/categories/gone": category(json!({"load_condition": {"type": "modonomicon:mod_loaded", "mod_id": "nowhere"}})),
                "b/entries/c/one": entry("one", json!({"pages": [
                    text_page("first", "1"),
                    with(text_page("never", "2"), json!({"load_condition": {"type": "modonomicon:false"}})),
                    text_page("last", "3"),
                ]})),
                "b/entries/c/one/pages/last": text_page("last", "new"),
                "b/entries/c/one/pages/more": text_page("more", "4"),
                "b/entries/c/one/pages/first": with(text_page("first", ""), json!({"load_condition": {"type": "modonomicon:false"}})),
                "b/entries/c/there": entry("there", json!({"load_condition": {"type": "modonomicon:mod_loaded", "mod_id": "there"}})),
                "b/entries/c/not": entry("not", json!({"load_condition": {"type": "modonomicon:mod_loaded", "mod_id": "nowhere"}})),
                "b/entries/gone/two": with(entry("two", json!({})), json!({"id": "a:gone/two", "category": "a:gone"})),
                "b/entries/c/lost": with(entry("lost", json!({})), json!({"category": "a:nowhere"})),
                "b/entries/c/bad": {"id": "a:c/bad"},
                "b/commands/say": {"command": "say hi"},
                "b/somewhere/else": {},
                "nobook/categories/c": category(json!({})),
            })),
            few,
        );
        assert_eq!(made.len(), 1);
        let book = made[0].read(few, false).unwrap();
        assert_eq!((book.id.as_str(), names(&book, "a:c")), ("a:b", vec!["a:c/one".to_owned(), "a:c/there".to_owned()]));
        assert_eq!(book.categories.len(), 1);
        assert!(book.commands.contains_key("a:say"));
        let one = book.entry("a:c/one").unwrap();
        assert!(matches!(one.kind, EntryKind::Content { .. }));
        // It keeps the place of the page with the same name.
        let ids = pages(&book, "a:c/one");
        assert!(ids.contains(&"last".to_owned()) && ids.contains(&"more".to_owned()), "{ids:?}");
        assert!(!ids.contains(&"first".to_owned()) && !ids.contains(&"never".to_owned()), "{ids:?}");
        // The player's game makes the same book of what the server sends.
        let mut sent = made[0].to_json();
        let back = load::Files::from_json(&mut sent).unwrap();
        assert_eq!(back, made[0]);
        assert_eq!(back.read(few, false).unwrap(), book);
    });
}

/// A kind of page as another mod would add it: it shows what stands in `gives`, without any recipe.
struct Gift(ItemStack);

impl RecipePage for Gift {
    fn height(&self) -> i32 {
        30
    }

    fn view(&self, _: &dyn Host, recipe: Option<&mod_api::Recipe>, second: bool) -> Option<View> {
        assert!(recipe.is_none());
        (!second).then(|| View { result: vec![self.0.clone()], data: Arc::new(7) })
    }

    fn draw(&self, _: &mut api::Pen<'_, '_, '_>, _: &View, _: [i32; 2], _: bool) {}
}

#[test]
fn another_mod_adds_a_kind_of_page() {
    api::add_page("gifts:gift", |host, json| {
        let json: Value = serde_json::from_str(json).map_err(|why| why.to_string())?;
        let id = Identifier::parse(json["gives"].as_str().ok_or("No key gives")?).map_err(|why| format!("{why:?}"))?;
        Ok(Arc::new(Gift(ItemStack::of(host.item_key(&id).ok_or("Unknown item")?))))
    });
    few(false, |few| {
        let read = |page: Value| {
            let page = with(json!({"id": "p", "text": ""}), page);
            Page::read(page.as_object().unwrap(), few)
        };
        assert_eq!(read(json!({"type": "nobody:gift"})).unwrap_err(), "Unknown book page type nobody:gift");
        assert_eq!(read(json!({"type": "gifts:gift"})).unwrap_err(), "No key gives");
        let gift = json!({"type": "gifts:gift", "gives": "minecraft:dirt"});
        let books = json!({
            "b/book": {"name": "B"},
            "b/categories/c": category(json!({})),
            "b/entries/c/one": entry("one", json!({"pages": [
                with(json!({"id": "p"}), gift.clone()),
                with(json!({"id": "q", "title1": "Mine"}), gift),
            ]})),
        });
        let made = load::load(files(books), few);
        let mut book = made[0].read(few, false).unwrap();
        book.build(few, &Problems::default()).unwrap();
        let pages = book.entry("a:c/one").unwrap().pages();
        let PageKind::Recipe { slots, icon, second_title, .. } = &pages[0].kind else { panic!() };
        // Its name and picture are those of what it gives.
        assert_eq!(pages[0].title.say(&|text| text.plain()), "A thing");
        assert_eq!(icon.clone(), few.item("minecraft:dirt"));
        assert!(slots[0].shown.is_some() && slots[1].shown.is_none() && *second_title == Words::default());
        assert_eq!(pages[1].title.say(&|text| text.plain()), "Mine");
    });
}

/// `BookViewerRecipePage.swapRecipes`: a lonely second recipe goes to the first place, with its kind and how it's shown.
#[test]
fn a_viewer_page_moves_a_lonely_second_recipe_up() {
    let page = |id: &str, more: Value| with(json!({"type": "modonomicon:viewer_recipe", "id": id, "text": ""}), more);
    let asks = json!({"output": [{"type": "item_stack", "value": {"id": "minecraft:dirt"}}]});
    let books = json!({
        "b/book": {"name": "B"},
        "b/categories/c": category(json!({})),
        "b/entries/c/one": entry("one", json!({"pages": [
            page("p", json!({"recipe_id_2": "a:x", "recipe2": {"scale": 0.5}})),
            page("q", json!({"recipe_id_2": "a:x", "recipe1": asks})),
        ]})),
    });
    few(false, |few| {
        let mut book = load::load(files(books), few)[0].read(few, false).unwrap();
        book.build(few, &Problems::default()).unwrap();
        let slots = |at: usize| match &book.entry("a:c/one").unwrap().pages()[at].kind {
            PageKind::Recipe { slots, .. } => slots.clone(),
            _ => panic!(),
        };
        let [first, second] = slots(0);
        assert_eq!((first.recipe.as_deref(), first.kind.as_deref()), (Some("a:x"), Some("kind of a:x")));
        assert_eq!((first.attribute.scale, second), (0.5, Slot::default()));
        let [first, second] = slots(1);
        assert!(first.recipe.is_none() && first.attribute.asks());
        assert_eq!(second.kind.as_deref(), Some("kind of a:x"));
    });
}

/// The original adds a category, an entry and a page to its own demo book, and to no other.
#[test]
fn the_demo_book_gets_what_the_original_adds() {
    few(false, |few| {
        let book = |name: &str| {
            let command = json!({
                "id": "modonomicon:features/command", "category": "modonomicon:features", "name": "E",
                "icon": "minecraft:stone", "x": 0, "y": 0, "pages": [text_page("first", "1")],
            });
            let named = |part: &str| format!("modonomicon:{name}/{part}");
            vec![
                (named("book"), json!({"name": "B"})),
                (named("categories/features"), category(json!({}))),
                (named("entries/features/command"), with(entry("one", json!({})), command)),
            ]
        };
        let mut made = load::load([book("demo"), book("other")].concat(), few);
        crate::model::demo::add(&mut made);
        for files in &made {
            let book = files.read(few, false).unwrap();
            let is_demo = book.id == "modonomicon:demo";
            assert_eq!(book.category("modonomicon:runtime_demo").is_some_and(|category| category.sort == 500), is_demo);
            let more: &[&str] = if is_demo { &["first", "runtime_api_demo"] } else { &["first"] };
            assert_eq!(pages(&book, "modonomicon:features/command"), more);
            if is_demo {
                assert_eq!(pages(&book, "modonomicon:runtime_demo/runtime_entry"), ["runtime_category_intro"]);
            }
        }
    });
}

fn shelf(few: &Few<'_>, books: Value, research: Value) -> Shelf {
    let books = load::load(files(books), few);
    let data = Data::read(&files(research), few).unwrap();
    Shelf::of(books.iter().map(|files| files.read(few, false).unwrap()).collect(), data, few)
}

fn nodes() -> Value {
    json!({
        "r/facts": [{"id": "a:seen", "toast": {"title": "t"}}, {"id": "a:paid"}],
        "r/values": [{"id": "a:insight"}],
        "r/nodes": [
            {"id": "a:first", "required_facts": ["a:seen"], "toast": {"title": "t"}, "stages": [
                {"id": "a:s1", "required_values": [{"value_id": "a:insight", "threshold": 2}],
                 "effects": [{"type": "modonomicon:experience", "amount": 5}, {"type": "modonomicon:grant_fact", "fact": "a:paid"}]},
                {"id": "a:s2", "completion": {"mode": "manual", "cost": [{"type": "modonomicon:levels", "amount": 3}]}},
            ]},
            {"id": "a:second", "required_stages": [{"node_id": "a:first", "stage_id": "a:s1"}]},
        ],
    })
}

#[test]
fn research_goes_on_by_itself_until_somebody_has_to_do_something() {
    few(false, |few| {
        let data = Data::read(&files(nodes()), few).unwrap();
        let there = |_: &str| true;
        let done = |change: &Change<'_>, node: &str| {
            change.state.completed(node) >= data.node(node).unwrap().stages.len() && change.state.stage_index(node) > 0
        };
        let mut change = Change::new(&data, State::default(), &there);
        change.reevaluate();
        assert!(!change.changed);
        assert!(change.grant_fact("a:seen") && !change.grant_fact("a:seen"));
        change.reevaluate();
        assert_eq!(change.news, [News::Fact("a:seen".into()), News::Node("a:first".into())]);
        assert_eq!((change.state.stage_index("a:first"), change.state.nodes.contains("a:second")), (1, false));
        change.add_value("a:insight", 2);
        change.reevaluate();
        // The first stage is done, and what waits for it opens. The second one waits for a click.
        assert_eq!((change.state.stage_index("a:first"), change.state.nodes.contains("a:second")), (2, true));
        assert!(change.state.facts.contains("a:paid"));
        assert_eq!(change.acts.len(), 1);
        assert!(!done(&change, "a:first") && done(&change, "a:second"));
        let stage = change.state.ready(&data, "a:first").unwrap();
        change.complete_manual("a:first", stage);
        assert!(done(&change, "a:first") && change.state.ready(&data, "a:first").is_none());
        // Set back, its effects can be given again.
        assert!(change.state.granted.contains("a:s1"));
        change.state.set_stage(&data, "a:first", 1);
        assert!(!change.state.granted.contains("a:s1"));
        let saved = change.state.to_json();
        assert_eq!(State::from_json(&saved).unwrap(), change.state);
    });
}

#[test]
fn wrong_research_is_told() {
    few(false, |few| {
        let why = |all: Value| Data::read(&files(all), few).map(|_| ()).unwrap_err();
        assert_eq!(why(json!({"r/facts": [{"id": "a:x"}, {"id": "a:x"}]})), "Duplicate fact id(s): [a:x]");
        assert_eq!(why(json!({"r/nodes": [{"id": "a:n", "required_facts": ["a:x"]}]})), "Unknown fact 'a:x' referenced by node 'a:n'");
        let hook = |more: Value| with(json!({"id": "a:h", "trigger_type": "modonomicon:advancement", "trigger_target": "a:t"}), more);
        assert!(why(json!({"r/hooks": [hook(json!({}))]})).ends_with("Hook 'a:h' must have exactly one of fact_id or value_id"));
        assert_eq!(why(json!({"r/hooks": [hook(json!({"value_id": "a:v"}))]})), "Unknown value 'a:v' referenced by hook 'a:h'");
        // Its file may lie one folder deeper, and is the same graph then.
        let data = Data::read(&files(json!({"generated/r/facts": [{"id": "a:x"}], "r/values": [{"id": "a:v"}]})), few).unwrap();
        assert_eq!(data.graphs.keys().collect::<Vec<_>>(), ["a:r"]);
        let order: Vec<_> = data.groups.iter().map(|group| group.id.as_str()).collect();
        assert_eq!(order, ["research", "items", "knowledge", "progress", "effects"].map(|name| format!("modonomicon:{name}")));
    });
}

#[test]
fn what_a_player_sees_follows_the_research() {
    few(false, |few| {
        let unlocked = |node: &str| json!({"condition": {"type": "modonomicon:research_node_unlocked", "node_id": node}});
        let parent = |id: &str| json!({"parents": [{"entry": id}]});
        let shelf = shelf(
            few,
            json!({
                "b/book": {"name": "B"},
                "b/categories/c": category(json!({})),
                "b/categories/d": category(json!({"condition": {"type": "modonomicon:category_has_visible_entries", "category_id": "a:d"}})),
                "b/entries/c/open": entry("open", json!({"parents": [{"entry": "a:c/nowhere"}]})),
                "b/entries/c/later": entry("later", with(unlocked("a:second"), parent("a:c/open"))),
                "b/entries/c/after": entry("after", with(unlocked("a:second"), parent("a:c/later"))),
                "b/entries/c/shy": entry("shy", with(unlocked("a:second"), json!({"hide_while_locked": true}))),
                "b/entries/c/wrong": entry("wrong", unlocked("a:unknown")),
                "b/entries/d/one": with(entry("one", unlocked("a:second")), json!({"id": "a:d/one", "category": "a:d"})),
            }),
            nodes(),
        );
        let book = shelf.book("a:b").unwrap().clone();
        let mut state = State::default();
        let shows = |state: &State| {
            let eyes = shelf.eyes(&book, state);
            ["open", "later", "after", "shy", "wrong"].map(|name| eyes.shows(book.entry(&format!("a:c/{name}")).unwrap()))
        };
        let sees_d = |state: &State| shelf.eyes(&book, state).sees_category(book.category("a:d").unwrap());
        assert_eq!(shows(&state), [Shows::Unlocked, Shows::Locked, Shows::Hidden, Shows::Hidden, Shows::Locked]);
        assert!(!sees_d(&state));
        state.nodes.insert("a:second".to_owned());
        state.stages.insert("a:second".to_owned(), 1);
        assert_eq!(shows(&state), [Shows::Unlocked, Shows::Unlocked, Shows::Unlocked, Shows::Unlocked, Shows::Locked]);
        assert!(sees_d(&state));
        // A parent that isn't there is told and left out.
        assert!(book.entry("a:c/open").unwrap().parents.is_empty());
        let told: Vec<_> = shelf.problems("a:b").into_iter().map(|problem| problem.message).collect();
        assert!(told.iter().any(|told| told.starts_with("Entry \"a:c/open\" has a parent that does not exist")), "{told:?}");
        assert!(told.iter().any(|told| told.starts_with("Unknown research node 'a:unknown'")), "{told:?}");
    });
}

#[test]
fn links_find_their_place() {
    few(false, |few| {
        let shelf = shelf(
            few,
            json!({
                "b/book": {"name": "B"},
                "b/categories/c": category(json!({})),
                "b/entries/c/one": entry("one", json!({"pages": [text_page("p", "1"), text_page("q", "2")]})),
                "b/commands/say": {"command": "say hi"},
            }),
            json!({}),
        );
        let find = |id: &str| shelf.book(id).cloned();
        let problems = Problems::default();
        let read = |text: &str| Link::read(Some("a:b"), text, &find, &problems);
        let link = |category: Option<&str>, entry: Option<&str>, page: Option<i32>, anchor: Option<&str>| {
            let own = |text: Option<&str>| text.map(str::to_owned);
            Ok(Link { book: "a:b".to_owned(), category: own(category), entry: own(entry), page, anchor: own(anchor) })
        };
        assert_eq!(read("book://a:b/x"), link(None, None, None, None));
        assert_eq!(read("category://c/"), link(Some("a:c"), None, None, None));
        assert_eq!(read("category://a:b/c"), link(Some("a:c"), None, None, None));
        assert_eq!(read("entry://c/one"), link(Some("a:c"), Some("a:c/one"), None, None));
        assert_eq!(read("Entry://a:b/c/one#1@q"), link(Some("a:c"), Some("a:c/one"), Some(1), Some("q")));
        assert!(problems.clone().into_found().is_empty());
        assert_eq!(read("entry://c/one#x"), link(Some("a:c"), Some("a:c/one"), None, None));
        assert!(!problems.clone().into_found().is_empty());
        for (text, why) in [
            ("book://b", "Invalid book id in link, expected fully qualified identifier: b"),
            ("book://a:x", "Invalid book link, book not found: a:x"),
            ("category://x", "Invalid category link, category not found in book: x"),
            ("entry://one", "Invalid entry link, expected category path and entry path: one"),
            ("entry://c/one#2", "Invalid entry link, page number not found in entry: c/one#2"),
            ("entry://c/one@z", "Invalid entry link, anchor not found in entry: c/one@z"),
        ] {
            assert_eq!(read(text), Err(why.to_owned()), "{text}");
        }
        let command = |text: &str| CommandLink::read(Some("a:b"), text, &find).map(|link| link.command);
        assert_eq!(command("command://say"), Ok("a:say".to_owned()));
        assert_eq!(command("command://a:b/say"), Ok("a:say".to_owned()));
        assert!(command("command://shout").is_err());
        let patchouli = PatchouliLink::read("patchouli://a:b//a:c/one", &problems).unwrap();
        assert_eq!((patchouli.entry.as_str(), patchouli.page), ("a:c/one", 0));
    });
}

#[test]
fn a_cost_takes_what_fits_and_leaves_enough_for_the_others() {
    few(false, |few| {
        let stack = |id: &str, count: u32| {
            let key = few.host.item_key(&Identifier::parse(id).unwrap()).unwrap();
            Some(ItemStack::new(key, count).unwrap())
        };
        let mut slots = vec![None; 41];
        (slots[0], slots[1]) = (stack("minecraft:stone", 3), stack("minecraft:dirt", 2));
        slots[5] = stack("minecraft:shears", 1);
        let fits = |item: &crate::items::Matcher, stack: &ItemStack| item.fits(stack, &|_, _| None);
        let wears = |stack: &ItemStack| Some(stack.item()) == few.item("minecraft:shears").map(|shears| shears.item());
        let purse = Purse { slots, selected: 0, levels: 4, free: false, fits: &fits, damageable: &wears };
        let costs = |all: Value| Cost::list(Some(&all), few).unwrap();
        let ground = |count: i32| json!({"type": "modonomicon:item", "item": {"tag": "minecraft:ground"}, "count": count});
        let stone = |count: i32| json!({"type": "modonomicon:item", "item": "minecraft:stone", "count": count});
        // The first takes stone, which it gives back because the second takes nothing else.
        let both = costs(json!([ground(2), stone(3)]));
        assert_eq!(plan(&both, &purse), Ok(vec![Taken::Items { slot: 1, count: 2 }, Taken::Items { slot: 0, count: 3 }]));
        let much = costs(json!([ground(3), stone(3), {"type": "modonomicon:levels", "amount": 5}]));
        assert_eq!(plan(&much, &purse), Err(vec![&much[1], &much[2]]));
        let tool = costs(json!([{"type": "modonomicon:levels", "amount": 4}, {"type": "modonomicon:durability", "item": "minecraft:shears", "amount": 7}]));
        assert_eq!(plan(&tool, &purse), Ok(vec![Taken::Wear { slot: 5, amount: 7 }, Taken::Levels(4)]));
        assert_eq!(both.iter().map(|cost| cost.held(&purse)).collect::<Vec<_>>(), [5, 3]);
        assert_eq!(plan(&much, &Purse { free: true, slots: Vec::new(), ..purse }), Ok(vec![]));
    });
}

/// The original's own example books, research and texts, from its source: `DEMO` is the folder `data/modonomicon/modonomicon`
/// and `WORDS` its `en_us.json`. Everything in them has to be right, but for what they show wrong on purpose.
#[test]
#[ignore = "needs the original's example books"]
fn the_originals_example_books_are_right() {
    fn walk(folder: &std::path::Path, name: &str, all: &mut Vec<(String, Value)>) {
        for file in std::fs::read_dir(folder).unwrap().map(|file| file.unwrap()) {
            let name = format!("{name}{}", file.file_name().to_str().unwrap());
            if file.path().is_dir() {
                walk(&file.path(), &format!("{name}/"), all);
            } else if let Some(name) = name.strip_suffix(".json") {
                let json = serde_json::from_slice(&std::fs::read(file.path()).unwrap()).unwrap();
                all.push((format!("modonomicon:{name}"), json));
            }
        }
    }
    let demo = std::path::PathBuf::from(std::env::var("DEMO").unwrap());
    let words: Object = serde_json::from_slice(&std::fs::read(std::env::var("WORDS").unwrap()).unwrap()).unwrap();
    few(true, |few| {
        let read = |folder: &str| {
            let mut all = Vec::new();
            walk(&demo.join(folder), "", &mut all);
            all
        };
        let books = read("books");
        let is_part = |name: &str| ["pages", "tabs"].iter().any(|part| name.split('/').any(|one| one == *part));
        let entries = books.iter().filter(|(name, _)| name.contains("/entries/") && !is_part(name)).count();
        let made = load::load(books, few);
        let data = Data::read(&crate::research::data::sorted(read("research")), few).unwrap();
        println!("{} facts, {} nodes, {} hooks", data.facts.len(), data.nodes.len(), data.hooks.len());
        let mut shelf = Shelf::of(made.iter().map(|files| files.read(few, false).unwrap()).collect(), data, few);
        assert_eq!(shelf.books.len(), 3);
        assert_eq!(shelf.books.iter().map(|book| book.entries.len()).sum::<usize>(), entries);
        let say = |text: &Text| {
            let key = text.plain();
            words.get(&key).and_then(Value::as_str).map(str::to_owned).unwrap_or(key)
        };
        let thing = |_: &str| Ok((few.item(BOOK).unwrap(), "A thing".to_owned()));
        let hover = |_: &ItemStack| TextHover::Item { id: BOOK.to_owned(), count: 1, components: None };
        shelf.make_words(
            &|book, books, text, problems| {
                Ok(Pen { book, books, problems, item: &thing, hover: &hover, font: book.font.clone() }.write(text))
            },
            &say,
        );
        for book in &shelf.books {
            let entries: Vec<&Arc<Entry>> = book.entries.values().collect();
            let pages: usize = entries.iter().map(|entry| entry.pages().len()).sum();
            println!("{}: {} categories, {} entries, {pages} pages", book.id, book.categories.len(), entries.len());
            assert!(matches!(book.description, Words::Rendered { .. } | Words::Ready(_)));
            for problem in shelf.problems(&book.id) {
                println!("  {}", problem.describe());
            }
        }
    });
    crate::log::print();
}
