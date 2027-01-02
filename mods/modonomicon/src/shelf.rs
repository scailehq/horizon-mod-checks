//! Everything that was made of the data packs' files, once for the server and once for a player's own game:
//! `BookDataManager`, `ResearchDataManager` and `MultiblockDataManager`.
use crate::game::{self, Around, Game};
use crate::json::{Result, Value};
use crate::log;
use crate::markdown::Paragraph;
use crate::model::build::World;
use crate::model::condition::{Condition, Facts};
use crate::model::demo;
use crate::model::link::Books;
use crate::model::load::{self, Files};
use crate::model::problem::{Problem, Problems};
use crate::model::{Book, Category, Entry};
use crate::multiblock::{self, Multiblock};
use crate::order;
use crate::recipes::Recipes;
use crate::research::data::{self, Data};
use crate::research::state::State;
use mod_api::{Host, Text};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex};

pub type Named = Vec<(String, Value)>;

/// What the server reads from the data packs: files by their name without the folder and `.json`.
#[derive(Clone, Debug, Default)]
pub struct Raw {
    pub books: Named,
    pub research: Named,
    pub multiblocks: Named,
}

/// The same, checked and put together: this goes to every player.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Parts {
    pub books: Vec<Files>,
    pub research: Named,
    pub multiblocks: Named,
}

impl Parts {
    pub fn new(raw: Raw, host: &dyn Host) -> Parts {
        let mut books = load::load(raw.books, &Game(host));
        demo::add(&mut books);
        Parts {
            books,
            research: data::sorted(raw.research),
            multiblocks: raw.multiblocks,
        }
    }

    pub fn to_json(&self) -> Value {
        serde_json::json!({
            "books": self.books.iter().map(Files::to_json).collect::<Value>(),
            "research": self.research,
            "multiblocks": self.multiblocks,
        })
    }

    pub fn from_json(mut value: Value) -> Option<Parts> {
        let mut take = |name: &str| value.get_mut(name).map(Value::take);
        let Some(Value::Array(mut books)) = take("books") else { return None };
        Some(Parts {
            books: books.iter_mut().map(Files::from_json).collect::<Option<_>>()?,
            research: serde_json::from_value(take("research")?).ok()?,
            multiblocks: serde_json::from_value(take("multiblocks")?).ok()?,
        })
    }
}

#[derive(Default)]
pub struct Shelf {
    /// In the order of the original's map.
    pub books: Vec<Arc<Book>>,
    /// Books that couldn't be built.
    failed: HashSet<String>,
    /// `BookErrorManager`.
    problems: Mutex<HashMap<String, Vec<Problem>>>,
    pub research: Data,
    pub multiblocks: HashMap<String, Arc<Multiblock>>,
    mods: HashSet<String>,
}

/// Makes paragraphs of a text of a book.
pub type Render<'a> = &'a dyn Fn(&Book, Books, &str, &Problems) -> Result<Vec<Paragraph>>;

pub struct Making<'a> {
    pub host: &'a dyn Host,
    pub recipes: &'a Recipes<'a>,
    pub say: &'a dyn Fn(&Text) -> String,
    /// Only a player's game has texts to show.
    pub render: Option<Render<'a>>,
    /// The parts came from another computer.
    pub sent: bool,
}

impl Shelf {
    pub fn new(parts: &Parts, making: &Making) -> Shelf {
        let known = Game(making.host);
        let research = Data::read(&parts.research, &known).unwrap_or_else(|why| {
            log::error(&format!("Failed to load research: {why}"));
            Data::read(&Vec::new(), &known).unwrap_or_default()
        });
        let multiblocks = multiblock::load(&parts.multiblocks, &known).unwrap_or_else(|why| {
            log::error(&format!("Failed to load multiblocks: {why}"));
            HashMap::new()
        });
        let names = multiblocks.keys().cloned().collect();
        let around = Around { game: Game(making.host), recipes: making.recipes, multiblocks: &names, say: making.say };
        let mut shelf = Shelf {
            research,
            multiblocks,
            mods: game::mods(making.host).into_iter().collect(),
            ..Shelf::default()
        };
        let mut books: Vec<_> = parts.books.iter().map(|files| (files.id.clone(), files)).collect();
        if making.sent {
            books = order::open_hash_map_at_once(books);
        }
        for (_, files) in books {
            match files.read(&known, making.sent) {
                Ok(book) => shelf.build(book, &around),
                Err(why) => log::error(&format!("Failed to load book '{}': {why}", files.id)),
            }
        }
        if let Some(render) = making.render {
            shelf.render(render, making.say);
        }
        shelf
    }

    fn build(&mut self, mut book: Book, world: &dyn World) {
        let problems = Problems::default();
        if let Err(why) = book.build(world, &problems) {
            problems.stopped(format!("Failed to build book '{}'", book.id), &why);
            self.failed.insert(book.id.clone());
        }
        self.add(&book.id, problems.into_found());
        self.books.push(Arc::new(book));
    }

    /// For the tests: books that were read already.
    #[cfg(test)]
    pub fn of(books: Vec<Book>, research: Data, world: &dyn World) -> Shelf {
        let mut shelf = Shelf { research, ..Shelf::default() };
        books.into_iter().for_each(|book| shelf.build(book, world));
        shelf
    }

    #[cfg(test)]
    pub fn make_words(&mut self, render: Render, say: &dyn Fn(&Text) -> String) {
        self.render(render, say);
    }

    /// `prerenderMarkdown`.
    fn render(&mut self, render: Render, say: &dyn Fn(&Text) -> String) {
        for at in 0..self.books.len() {
            let book = self.books[at].clone();
            let problems = Problems::default();
            if self.is_broken(&book.id) {
                problems.wrong(format!(
                    "Cannot render markdown for book '{} because of errors during book build'",
                    book.id
                ));
            } else {
                let books = self.books.clone();
                let find = |id: &str| books.iter().find(|book| book.id == id).cloned();
                let mut done = (*book).clone();
                done.render(say, &|text, problems| render(&book, &find, text, problems), &problems);
                self.books[at] = Arc::new(done);
            }
            self.add(&book.id, problems.into_found());
        }
    }

    fn add(&self, book: &str, found: Vec<Problem>) {
        if found.is_empty() {
            return;
        }
        for problem in &found {
            log::warn(&format!("BookErrorManager.error() called for book: {book} with error: {}", problem.describe()));
        }
        let mut problems = self.problems.lock().unwrap_or_else(|broken| broken.into_inner());
        problems.entry(book.to_owned()).or_default().extend(found);
    }

    pub fn book(&self, id: &str) -> Option<&Arc<Book>> {
        self.books.iter().find(|book| book.id == id)
    }

    pub fn problems(&self, book: &str) -> Vec<Problem> {
        let problems = self.problems.lock().unwrap_or_else(|broken| broken.into_inner());
        problems.get(book).cloned().unwrap_or_default()
    }

    pub fn has_failed(&self, book: &str) -> bool {
        self.failed.contains(book)
    }

    /// Whether the original shows its errors instead of the book.
    pub fn is_broken(&self, book: &str) -> bool {
        self.has_failed(book) || self.problems(book).iter().any(|problem| problem.blocks)
    }

    /// What a player sees of a book.
    pub fn eyes<'a>(&'a self, book: &'a Book, state: &'a State) -> Eyes<'a> {
        Eyes { shelf: self, book, state, wrong: RefCell::default() }
    }

    /// `BookVisibilitySnapshots.collect` of every book that could be built.
    pub fn seen(&self, state: &State) -> HashMap<String, Seen> {
        let books = self.books.iter().filter(|book| !self.has_failed(&book.id));
        books.map(|book| (book.id.clone(), self.eyes(book, state).everything())).collect()
    }
}

/// The categories and entries that a player can open.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    pub categories: BTreeSet<String>,
    pub entries: BTreeSet<String>,
}

/// `EntryDisplayState`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shows {
    Hidden,
    Locked,
    Unlocked,
}

/// `BookVisibilityService` for one player and one book.
pub struct Eyes<'a> {
    shelf: &'a Shelf,
    book: &'a Book,
    state: &'a State,
    wrong: RefCell<Vec<String>>,
}

impl Facts for Eyes<'_> {
    fn book(&self) -> &str {
        &self.book.id
    }

    fn has_mod(&self, id: &str) -> bool {
        self.shelf.mods.contains(id)
    }

    fn has_visible_entries(&self, category: &str) -> Option<bool> {
        let category = self.book.category(category)?;
        Some(self.book.entries_of(category).any(|entry| self.sees_entry(entry)))
    }

    fn node_complete(&self, node: &str) -> Option<bool> {
        let node = self.shelf.research.node(node)?;
        Some(self.state.nodes.contains(&node.id) && self.state.completed(&node.id) >= node.stages.len())
    }

    fn stage_complete(&self, node: &str, stage: &str) -> Option<bool> {
        self.shelf.research.stages.get(stage)?;
        Some(self.state.stage_done(&self.shelf.research, node, stage) == Some(true))
    }

    fn wrong(&self, message: String) {
        self.wrong.borrow_mut().push(message);
    }
}

impl Drop for Eyes<'_> {
    fn drop(&mut self) {
        let mut wrong = self.wrong.take();
        if wrong.is_empty() {
            return;
        }
        // Said once: this is asked for every frame.
        let known = self.shelf.problems(&self.book.id);
        wrong.sort();
        wrong.dedup();
        wrong.retain(|message| !known.iter().any(|problem| problem.message == *message));
        let problems = Problems::default();
        wrong.into_iter().for_each(|message| problems.wrong(message));
        self.shelf.add(&self.book.id, problems.into_found());
    }
}

impl Eyes<'_> {
    /// Something that can't be asked is told in the log, and hidden.
    pub fn sees(&self, condition: &Condition) -> bool {
        condition.test(self).unwrap_or_else(|why| {
            self.wrong(why);
            false
        })
    }

    pub fn sees_category(&self, category: &Category) -> bool {
        self.sees(&category.condition)
    }

    pub fn sees_entry(&self, entry: &Entry) -> bool {
        self.sees(&entry.condition)
    }

    /// `getEntryDisplayState`.
    pub fn shows(&self, entry: &Entry) -> Shows {
        if self.sees_entry(entry) {
            return Shows::Unlocked;
        }
        if !entry.parents.is_empty() {
            let mut parents = entry.parents.iter().filter_map(|parent| self.book.entry(&parent.entry));
            let there = match entry.any_parent_shows {
                true => parents.any(|parent| self.sees_entry(parent)),
                false => parents.all(|parent| self.sees_entry(parent)),
            };
            if !there {
                return Shows::Hidden;
            }
        }
        if entry.hide_while_locked { Shows::Hidden } else { Shows::Locked }
    }

    pub fn everything(&self) -> Seen {
        let mut seen = Seen::default();
        for category in self.book.categories.iter().filter(|category| self.sees_category(category)) {
            seen.categories.insert(category.id.clone());
            let entries = self.book.entries_of(category).filter(|entry| self.sees_entry(entry));
            seen.entries.extend(entries.map(|entry| entry.id.clone()));
        }
        seen
    }
}
