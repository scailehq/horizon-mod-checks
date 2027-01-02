//! Makes books of the files in the data packs, `BookDataManager`.
use super::condition::Condition;
use super::page::{Page, Tab};
use super::theme::Theme;
use super::{Book, Category, Command, Entry, Known};
use crate::json::{self, Object, Result, Value, object, or};
use crate::{ids, log, order};
use std::collections::HashSet;
use std::sync::Arc;

/// The files of one book, checked and put together. This is also what a player's game gets from the server.
#[derive(Clone, Debug, PartialEq)]
pub struct Files {
    pub id: String,
    pub book: Value,
    pub theme: Value,
    pub categories: Vec<(String, Value)>,
    pub entries: Vec<Value>,
    pub commands: Vec<(String, Value)>,
    pub macros: Vec<(String, String)>,
}

impl Files {
    pub fn to_json(&self) -> Value {
        let named = |all: &[(String, Value)]| -> Value {
            all.iter().map(|(id, value)| serde_json::json!([id, value])).collect()
        };
        serde_json::json!({
            "id": self.id,
            "book": self.book,
            "theme": self.theme,
            "categories": named(&self.categories),
            "entries": self.entries,
            "commands": named(&self.commands),
            "macros": self.macros,
        })
    }

    pub fn from_json(value: &mut Value) -> Option<Files> {
        let mut take = |name: &str| value.get_mut(name).map(Value::take);
        let named = |value: Value| -> Option<Vec<(String, Value)>> { serde_json::from_value(value).ok() };
        Some(Files {
            id: serde_json::from_value(take("id")?).ok()?,
            book: take("book")?,
            theme: take("theme")?,
            categories: named(take("categories")?)?,
            entries: serde_json::from_value(take("entries")?).ok()?,
            commands: named(take("commands")?)?,
            macros: serde_json::from_value(take("macros")?).ok()?,
        })
    }

    /// `sent`: it came from another computer. The original then puts everything in new maps, in the order of the old ones.
    pub fn read(&self, known: &dyn Known, sent: bool) -> Result<Book> {
        let theme = if self.theme.is_null() { Theme::default() } else { Theme::read(object(&self.theme))? };
        let mut book = Book::read(&self.id, object(&self.book), theme, known)?;
        book.macros = self.macros.clone();
        let categories = self.categories.iter().map(|(id, json)| {
            Category::read(id, object(json), known).map(|category| (id.clone(), category))
        });
        let categories = again(categories.collect::<Result<_>>()?, sent);
        book.categories = categories.into_iter().map(|(_, category)| category).collect();
        let mut inside: Vec<Vec<(String, ())>> = vec![Vec::new(); book.categories.len()];
        for json in &self.entries {
            let entry = Entry::read(object(json), known)?;
            if let Some(at) = book.categories.iter().position(|category| category.id == entry.category) {
                inside[at].push((entry.id.clone(), ()));
            }
            // The same name in two categories: only the first one is in the book.
            book.entries.entry(entry.id.clone()).or_insert_with(|| Arc::new(entry));
        }
        for (category, ids) in book.categories.iter_mut().zip(inside) {
            category.entries = again(ids, sent).into_iter().map(|(id, ())| id).collect();
        }
        for (id, json) in &self.commands {
            book.commands.insert(id.clone(), Command::read(id, object(json))?);
        }
        Ok(book)
    }
}

fn again<T>(items: Vec<(String, T)>, sent: bool) -> Vec<(String, T)> {
    let once = order::open_hash_map(items);
    if sent { order::open_hash_map(once) } else { once }
}

/// A file: its name without the folder and `.json`, and what is in it.
type File<'a> = (&'a str, &'a Object);

#[derive(Default)]
struct Sorted<'a> {
    books: Vec<File<'a>>,
    themes: Vec<File<'a>>,
    categories: Vec<File<'a>>,
    entries: Vec<File<'a>>,
    commands: Vec<File<'a>>,
    pages: Vec<File<'a>>,
    tabs: Vec<File<'a>>,
}

/// In the order that Java's `HashMap` gives them.
fn hashed<'a>(files: Vec<File<'a>>) -> Vec<File<'a>> {
    let named = files.into_iter().map(|(id, json)| (id.to_owned(), (id, json))).collect();
    order::hash_map(named).into_iter().map(|(_, file)| file).collect()
}

fn sort<'a>(files: &'a [(String, Value)]) -> Sorted<'a> {
    let all: HashSet<&str> = files.iter().map(|(id, _)| id.as_str()).collect();
    let content: Vec<(String, (&str, &Value))> =
        files.iter().map(|(id, json)| (id.clone(), (id.as_str(), json))).collect();
    let mut sorted = Sorted::default();
    for (_, (id, json)) in order::hash_map(content) {
        let Value::Object(json) = json else {
            log::error(&format!("Not a JSON Object: {id}"));
            continue;
        };
        let parts: Vec<&str> = ids::path(id).split('/').collect();
        let list = match parts.get(1).copied() {
            Some("book") => &mut sorted.books,
            Some("theme") => &mut sorted.themes,
            Some("categories") => &mut sorted.categories,
            Some("commands") => &mut sorted.commands,
            Some("entries") => {
                let is_tab = parts.len() >= 6 && parts[parts.len() - 2] == "tabs" && {
                    let entry = parts[..parts.len() - 2].join("/");
                    all.contains(format!("{}:{entry}", ids::namespace(id)).as_str())
                };
                if is_tab {
                    &mut sorted.tabs
                } else if parts.len() > 3 && parts[2..parts.len() - 1].contains(&"pages") {
                    &mut sorted.pages
                } else {
                    &mut sorted.entries
                }
            }
            _ => {
                let book = book_of(id);
                log::warn(&format!(
                    "Found unknown content for book '{book}': '{id}'. Should be one of: [File: book.json, File: \
                     theme.json, Directory: entries/, Directory: entries/<category>/<entry>/pages/, Directory: \
                     entries/<category>/<entry>/tabs/, Directory: categories/, Directory: commands/]"
                ));
                continue;
            }
        };
        list.push((id, json));
    }
    for list in [&mut sorted.books, &mut sorted.themes, &mut sorted.categories, &mut sorted.entries, &mut sorted.commands] {
        *list = hashed(std::mem::take(list));
    }
    // These go by their whole name.
    sorted.pages.sort_by_key(|file| file.0);
    sorted.tabs.sort_by_key(|file| file.0);
    sorted
}

fn book_of(file: &str) -> String {
    format!("{}:{}", ids::namespace(file), ids::path(file).split('/').next().unwrap_or_default())
}

/// The name of a category, entry or command file inside its book.
fn inner_of(file: &str) -> String {
    let path: Vec<&str> = ids::path(file).split('/').skip(2).collect();
    format!("{}:{}", ids::namespace(file), path.join("/"))
}

/// Whether something with this `load_condition` stays.
fn stays(json: &Object, element: &str, known: &dyn Known) -> Result<bool> {
    const KEY: &str = "load_condition";
    if !json.contains_key(KEY) {
        return Ok(true);
    }
    let written = json::need_object(json, KEY)?;
    let condition = Condition::read(written, known)?;
    if !condition.works_while_loading() {
        let kind = json::id(written, "type")?;
        return Err(format!(
            "Condition type '{kind}' used in '{KEY}' of {element} cannot be evaluated at load time. Use it as 'condition' instead."
        ));
    }
    Ok(condition.test_while_loading(known))
}

/// `BookJsonPreprocessing.process` of an entry: its pages and tabs have conditions too.
fn entry_stays(json: &Object, element: &str, known: &dyn Known) -> Result<Option<Object>> {
    if !stays(json, element, known)? {
        return Ok(None);
    }
    let mut json = json.clone();
    for name in ["pages", "tabs"] {
        let Some(Value::Array(all)) = json.get_mut(name) else { continue };
        for one in std::mem::take(all) {
            if !one.is_object() || stays(object(&one), element, known)? {
                all.push(one);
            }
        }
    }
    Ok(Some(json))
}

struct Loading<'a> {
    known: &'a dyn Known,
    books: Vec<Files>,
    /// Categories and entries that a condition took away, with their book.
    gone: HashSet<(String, String)>,
}

/// Where a page or tab file belongs.
struct Spot {
    book: String,
    category: String,
    entry: String,
}

impl Loading<'_> {
    fn book(&mut self, id: &str) -> Option<&mut Files> {
        self.books.iter_mut().find(|book| book.id == id)
    }

    fn category(&mut self, file: File) -> Result<()> {
        let (book, id) = (book_of(file.0), inner_of(file.0));
        if !stays(file.1, &id, self.known)? {
            self.gone.insert((book, id));
            return Ok(());
        }
        Category::read(&id, file.1, self.known)?;
        let json = Value::Object(file.1.clone());
        match self.book(&book) {
            Some(book) => book.categories.push((id, json)),
            None => lost("category", file.0, &book),
        }
        Ok(())
    }

    fn entry(&mut self, file: File) -> Result<()> {
        let (book, source) = (book_of(file.0), inner_of(file.0));
        if let Some(category) = json::maybe::<String>(file.1, "category")?
            && self.gone.contains(&(book.clone(), ids::parse(&category)?))
        {
            self.gone.insert((book, source));
            return Ok(());
        }
        let Some(json) = entry_stays(file.1, &source, self.known)? else {
            self.gone.insert((book, source));
            return Ok(());
        };
        let entry = Entry::read(&json, self.known).map_err(|why| format!("Failed to decode entry: {why}"))?;
        let Some(files) = self.book(&book) else {
            lost("entry", file.0, &book);
            return Ok(());
        };
        if !files.categories.iter().any(|(id, _)| *id == entry.category) {
            let (name, category) = (file.0, &entry.category);
            log::warn(&format!(
                "Failed to load entry '{name}': category '{category}' not found in book '{book}'. The entry will be skipped."
            ));
            return Ok(());
        }
        let same = |other: &Value| {
            let other = object(other);
            json::id(other, "id").is_ok_and(|id| id == entry.id)
                && json::strict(other, "category").is_ok_and(|category| category == entry.category)
        };
        if !files.entries.iter().any(same) {
            files.entries.push(Value::Object(json));
        }
        Ok(())
    }

    fn command(&mut self, file: File) -> Result<()> {
        let (book, id) = (book_of(file.0), inner_of(file.0));
        Command::read(&id, file.1)?;
        match self.book(&book) {
            Some(files) => files.commands.push((id, Value::Object(file.1.clone()))),
            None => lost("command", file.0, &book),
        }
        Ok(())
    }

    /// The entry a page or tab file is for. `at` is the place of the word `pages` or `tabs` in its path.
    fn spot(file: &str, at: usize) -> Spot {
        let parts: Vec<&str> = ids::path(file).split('/').collect();
        let named = |path: &[&str]| format!("{}:{}", ids::namespace(file), path.join("/"));
        Spot { book: book_of(file), category: named(&parts[2..at - 1]), entry: named(&parts[2..at]) }
    }

    fn entry_at(&mut self, spot: &Spot, kind: &str) -> Option<&mut Object> {
        let wrong = |what: &str, id: &str| {
            log::warn(&format!("{kind} file references {what}: {id}"));
            None
        };
        let Some(book) = self.book(&spot.book) else {
            return wrong("unknown book", &spot.book);
        };
        if !book.categories.iter().any(|(id, _)| *id == spot.category) {
            return wrong("unknown category", &spot.category);
        }
        let mut entries = book.entries.iter_mut().filter_map(Value::as_object_mut);
        let found = entries.find(|entry| {
            json::id(entry, "id").is_ok_and(|id| id == spot.entry)
                && json::strict(entry, "category").is_ok_and(|category| category == spot.category)
        });
        match found {
            None => wrong("unknown entry", &spot.entry),
            Some(entry) if !json::id(entry, "type").is_ok_and(|kind| kind == ids::own("content")) => {
                wrong("non-content entry", &spot.entry)
            }
            entry => entry,
        }
    }

    /// Puts the pages or the tabs that have their own files into their entries.
    fn merge(&mut self, files: &[File], pages: bool) {
        let (kind, name) = if pages { ("Page", "pages") } else { ("Tab", "tabs") };
        // Per file: where it goes, its number and what is in it, or None when a condition took it away.
        let mut found: Vec<(Spot, i32, String, Option<Value>)> = Vec::new();
        for (file, json) in files {
            match self.part(file, json, pages) {
                Ok(Some(part)) => found.push(part),
                Ok(None) => {}
                Err(why) => {
                    let kind = kind.to_lowercase();
                    log::warn(&format!("Failed to load {kind} file '{file}': {why}"));
                }
            }
        }
        found.sort_by_key(|part| part.1);
        let id_is = |value: &Value, id: &str| value.get("id").and_then(Value::as_str) == Some(id);
        for (spot, _, id, json) in found.iter().filter(|part| part.3.is_some()) {
            let (Some(entry), Some(json)) = (self.entry_at(spot, kind), json) else { continue };
            let list = entry.entry(name).or_insert_with(|| Value::Array(Vec::new()));
            let Value::Array(list) = list else { continue };
            match list.iter_mut().find(|old| id_is(old, id)) {
                Some(old) => *old = json.clone(),
                None => list.push(json.clone()),
            }
        }
        for (spot, _, id, _) in found.iter().filter(|part| part.3.is_none()) {
            let same = |other: &Spot| other.book == spot.book && other.entry == spot.entry;
            if found.iter().any(|(other, _, name, json)| json.is_some() && name == id && same(other)) {
                continue;
            }
            let Some(book) = self.book(&spot.book) else { continue };
            for entry in book.entries.iter_mut().filter(|entry| id_is(entry, &spot.entry)) {
                if let Some(Value::Array(list)) = entry.get_mut(name) {
                    list.retain(|old| !id_is(old, id));
                }
            }
        }
    }

    #[allow(clippy::type_complexity)]
    fn part(&mut self, file: &str, json: &Object, pages: bool) -> Result<Option<(Spot, i32, String, Option<Value>)>> {
        let parts: Vec<&str> = ids::path(file).split('/').collect();
        let at = if pages { parts.iter().position(|part| *part == "pages") } else { parts.len().checked_sub(2) };
        let kind = if pages { "Page" } else { "Tab" };
        let Some(at) = at.filter(|at| *at >= 4) else {
            log::warn(&format!("Invalid {} file path structure: {file}", kind.to_lowercase()));
            return Ok(None);
        };
        let spot = Self::spot(file, at);
        if [&spot.category, &spot.entry].iter().any(|id| self.gone.contains(&(spot.book.clone(), (*id).clone()))) {
            return Ok(None);
        }
        let name = parts[parts.len() - 1];
        if !stays(json, &spot.entry, self.known)? {
            let id = if pages { json::maybe::<String>(json, "id")? } else { Some(name.to_owned()) };
            return Ok(id.map(|id| (spot, 0, id, None)));
        }
        if self.entry_at(&spot, kind).is_none() {
            return Ok(None);
        }
        let mut json = json.clone();
        let sort = or(&json, "sort_number", -1);
        let wrong = |why: String| format!("Failed to decode {} for {}: {why}", kind.to_lowercase(), spot.entry);
        let id = if pages {
            Page::read(&json, self.known).map_err(wrong)?.id
        } else {
            json.insert("id".to_owned(), name.into());
            if let Some(Value::Object(page)) = json.get_mut("page") {
                page.entry("id").or_insert_with(|| name.into());
            }
            Tab::read(&json, self.known).map_err(wrong)?;
            name.to_owned()
        };
        Ok(Some((spot, sort?, id, Some(Value::Object(json)))))
    }
}

fn lost(kind: &str, file: &str, book: &str) {
    log::warn(&format!(
        "Failed to load {kind} '{file}': book '{book}' was not loaded (missing or invalid book.json). The {kind} will be skipped."
    ));
}

/// Every book. `files` are those of `modonomicon/books`, by name without the folder and `.json`. What is wrong with a
/// file is only in the log: the original forgets it before a player could see it.
pub fn load(mut files: Vec<(String, Value)>, known: &dyn Known) -> Vec<Files> {
    files.sort_by(|a, b| ids::compare(&a.0, &b.0));
    let sorted = sort(&files);
    let mut loading = Loading { known, books: Vec::new(), gone: HashSet::new() };
    let tell = |kind: &str, file: &str, done: Result<()>| {
        if let Err(why) = done {
            log::warn(&format!("Failed to load {kind} '{file}': {why}"));
        }
    };
    let mut themes: Vec<(String, &Object)> = Vec::new();
    for (file, json) in &sorted.themes {
        let read = Theme::read(json).map(|_| themes.push((book_of(file), json)));
        tell("theme", file, read);
    }
    for (file, json) in &sorted.books {
        let id = book_of(file);
        let theme = themes.iter().find(|theme| theme.0 == id).map(|theme| theme.1);
        let read = Book::read(&id, json, Theme::default(), known).map(|_| {
            loading.books.push(Files {
                id: id.clone(),
                book: Value::Object((*json).clone()),
                theme: theme.map_or(Value::Null, |theme| Value::Object(theme.clone())),
                categories: Vec::new(),
                entries: Vec::new(),
                commands: Vec::new(),
                macros: Vec::new(),
            });
        });
        tell("book", file, read);
    }
    for file in &sorted.categories {
        let done = loading.category(*file);
        tell("category", file.0, done);
    }
    for file in &sorted.entries {
        let done = loading.entry(*file);
        tell("entry", file.0, done);
    }
    loading.merge(&sorted.pages, true);
    loading.merge(&sorted.tabs, false);
    for file in &sorted.commands {
        let done = loading.command(*file);
        tell("command", file.0, done);
    }
    let books = loading.books.into_iter().map(|book| (book.id.clone(), book)).collect();
    order::open_hash_map(books).into_iter().map(|(_, book)| book).collect()
}
