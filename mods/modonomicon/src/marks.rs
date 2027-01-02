//! Where a player was in each book, and what they read: `BookStatesSaveData` of one player.
use crate::ids;
use crate::json::{self, Object, Read, Result, Value, need, object, or};
use mod_api::{AttachmentCodec, AttachmentError, Compound, OwnerAttachmentType, Tag};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

/// `BookAddress`: a place in a book.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Address {
    pub book: String,
    pub category: Option<String>,
    pub ignore_saved_category: bool,
    pub entry: Option<String>,
    pub ignore_saved_entry: bool,
    pub page: i32,
    pub ignore_saved_page: bool,
    pub display_page: i32,
}

impl Address {
    /// `BookAddress.of`.
    pub fn of(book: &str, category: Option<&str>, entry: Option<&str>, page: i32) -> Address {
        Address {
            book: book.to_owned(),
            category: category.map(str::to_owned),
            entry: entry.map(str::to_owned),
            page,
            display_page: -1,
            ..Address::default()
        }
    }

    /// `BookAddress.ignoreSaved`.
    pub fn exactly(book: &str, category: Option<&str>, entry: Option<&str>, page: i32) -> Address {
        Address {
            ignore_saved_category: true,
            ignore_saved_entry: true,
            ignore_saved_page: true,
            ..Address::of(book, category, entry, page)
        }
    }

    pub fn to_json(&self) -> Value {
        let mut json = Object::new();
        json.insert("bookId".into(), json!(self.book));
        if let Some(id) = &self.category {
            json.insert("categoryId".into(), json!(id));
        }
        json.insert("ignoreSavedCategory".into(), json!(self.ignore_saved_category));
        if let Some(id) = &self.entry {
            json.insert("entryId".into(), json!(id));
        }
        json.insert("ignoreSavedEntry".into(), json!(self.ignore_saved_entry));
        json.insert("page".into(), json!(self.page));
        json.insert("ignoreSavedPage".into(), json!(self.ignore_saved_page));
        json.insert("displayPage".into(), json!(self.display_page));
        Value::Object(json)
    }

    pub fn from_json(value: &Value) -> Result<Address> {
        let json = object(value);
        Ok(Address {
            book: json::id(json, "bookId")?,
            category: json::maybe_id(json, "categoryId")?,
            ignore_saved_category: need(json, "ignoreSavedCategory")?,
            entry: json::maybe_id(json, "entryId")?,
            ignore_saved_entry: need(json, "ignoreSavedEntry")?,
            page: need(json, "page")?,
            ignore_saved_page: need(json, "ignoreSavedPage")?,
            display_page: or(json, "displayPage", -1)?,
        })
    }
}

/// `EntryVisualState`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EntryMark {
    pub open_page: i32,
    pub unread: bool,
}

/// `CategoryVisualState`.
#[derive(Clone, Debug, PartialEq)]
pub struct CategoryMark {
    pub entries: BTreeMap<String, EntryMark>,
    pub scroll: [f32; 2],
    pub zoom: f32,
    pub open_entry: Option<String>,
    /// Which two pages of a list were open.
    pub open_page: i32,
    pub unread: bool,
}

impl Default for CategoryMark {
    fn default() -> CategoryMark {
        CategoryMark { entries: BTreeMap::new(), scroll: [0.0; 2], zoom: 0.7, open_entry: None, open_page: 0, unread: false }
    }
}

/// `BookVisualState`, and the rest that is kept for a book.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BookMark {
    pub categories: BTreeMap<String, CategoryMark>,
    pub open_category: Option<String>,
    pub open_page: i32,
    pub bookmarks: Vec<Address>,
    pub read_entries: BTreeSet<String>,
    pub read_categories: BTreeSet<String>,
    pub used_commands: BTreeMap<String, i32>,
    /// When an entry was there for the first time, in milliseconds since 1970.
    pub unlocked: BTreeMap<String, i64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Marks {
    pub books: BTreeMap<String, BookMark>,
}

impl Marks {
    pub fn book(&mut self, id: &str) -> &mut BookMark {
        if !self.books.contains_key(id) {
            self.books.insert(id.to_owned(), BookMark::default());
        }
        self.books.get_mut(id).unwrap()
    }

    pub fn category(&mut self, book: &str, id: &str) -> &mut CategoryMark {
        self.book(book).categories.entry(id.to_owned()).or_default()
    }

    pub fn entry(&mut self, book: &str, category: &str, id: &str) -> &mut EntryMark {
        self.category(book, category).entries.entry(id.to_owned()).or_default()
    }

    pub fn category_seen(&self, book: &str, id: &str) -> CategoryMark {
        self.books.get(book).and_then(|book| book.categories.get(id)).cloned().unwrap_or_default()
    }

    pub fn entry_seen(&self, book: &str, category: &str, id: &str) -> EntryMark {
        let book = self.books.get(book);
        let category = book.and_then(|book| book.categories.get(category));
        category.and_then(|category| category.entries.get(id)).cloned().unwrap_or_default()
    }

    /// Whether an entry of a category was never opened, or the category itself.
    pub fn is_unread(&self, book: &str, category: &str, entry: Option<&str>) -> bool {
        let Some(category) = self.books.get(book).and_then(|book| book.categories.get(category)) else { return false };
        match entry {
            Some(entry) => category.entries.get(entry).is_some_and(|entry| entry.unread),
            None => category.unread,
        }
    }

    /// `canRunCommand`: `max` is -1 for as often as somebody wants.
    pub fn may_run(&self, book: &str, command: &str, max: i32) -> bool {
        let used = self.books.get(book).and_then(|book| book.used_commands.get(command));
        max == -1 || used.copied().unwrap_or(0) < max
    }

    /// In a world of one's own the original's game and server look at the same marks. Here the server tells its own:
    /// what is `new` there since it told the `old` ones counts, everything else stays as the player left it.
    pub fn follow(&mut self, old: &Marks, new: &Marks) {
        fn follow<T: Clone + PartialEq>(mine: &mut T, old: &T, new: &T) {
            if new != old {
                *mine = new.clone();
            }
        }
        for (id, new) in &new.books {
            let old = old.books.get(id).cloned().unwrap_or_default();
            let mine = self.book(id);
            follow(&mut mine.open_category, &old.open_category, &new.open_category);
            follow(&mut mine.open_page, &old.open_page, &new.open_page);
            follow(&mut mine.bookmarks, &old.bookmarks, &new.bookmarks);
            follow(&mut mine.read_entries, &old.read_entries, &new.read_entries);
            follow(&mut mine.read_categories, &old.read_categories, &new.read_categories);
            follow(&mut mine.used_commands, &old.used_commands, &new.used_commands);
            follow(&mut mine.unlocked, &old.unlocked, &new.unlocked);
            for (id, new) in &new.categories {
                let old = old.categories.get(id).cloned().unwrap_or_default();
                let mine = mine.categories.entry(id.clone()).or_default();
                follow(&mut mine.scroll, &old.scroll, &new.scroll);
                follow(&mut mine.zoom, &old.zoom, &new.zoom);
                follow(&mut mine.open_entry, &old.open_entry, &new.open_entry);
                follow(&mut mine.open_page, &old.open_page, &new.open_page);
                follow(&mut mine.unread, &old.unread, &new.unread);
                for (id, new) in &new.entries {
                    let old = old.entries.get(id).cloned().unwrap_or_default();
                    let mine = mine.entries.entry(id.clone()).or_default();
                    follow(&mut mine.open_page, &old.open_page, &new.open_page);
                    follow(&mut mine.unread, &old.unread, &new.unread);
                }
            }
        }
    }

    pub fn to_json(&self) -> Value {
        let books = self.books.iter().map(|(id, book)| {
            let categories = book.categories.iter().map(|(id, category)| {
                let entries = category.entries.iter().map(|(id, entry)| {
                    (id.clone(), json!({ "openPagesIndex": entry.open_page, "unread": entry.unread }))
                });
                let mut json = Object::new();
                json.insert("entryStates".into(), Value::Object(entries.collect()));
                json.insert("scrollX".into(), json!(category.scroll[0]));
                json.insert("scrollY".into(), json!(category.scroll[1]));
                json.insert("targetZoom".into(), json!(category.zoom));
                if let Some(entry) = &category.open_entry {
                    json.insert("openEntry".into(), json!(entry));
                }
                json.insert("openPagesIndex".into(), json!(category.open_page));
                json.insert("unread".into(), json!(category.unread));
                (id.clone(), Value::Object(json))
            });
            let mut json = Object::new();
            json.insert("categoryStates".into(), Value::Object(categories.collect()));
            if let Some(category) = &book.open_category {
                json.insert("openCategory".into(), json!(category));
            }
            json.insert("openPagesIndex".into(), json!(book.open_page));
            json.insert("bookmarks".into(), book.bookmarks.iter().map(Address::to_json).collect());
            json.insert("readEntries".into(), json!(book.read_entries));
            json.insert("readCategories".into(), json!(book.read_categories));
            json.insert("usedCommands".into(), json!(book.used_commands));
            json.insert("unlockTimestamps".into(), json!(book.unlocked));
            (id.clone(), Value::Object(json))
        });
        Value::Object(books.collect())
    }

    pub fn from_json(value: &Value) -> Result<Marks> {
        fn map<T>(json: &Object, name: &str, read: impl Fn(&Value) -> Result<T>) -> Result<BTreeMap<String, T>> {
            let Some(all) = json.get(name) else { return Ok(BTreeMap::new()) };
            object(all).iter().map(|(id, value)| Ok((ids::parse(id)?, read(value)?))).collect()
        }
        let set = |json: &Object, name: &str| -> Result<BTreeSet<String>> {
            json::list(json, name)?.iter().map(|id| json::Id::read(name, id).map(|id| id.0)).collect()
        };
        let entry = |value: &Value| {
            let json = object(value);
            Ok(EntryMark { open_page: need(json, "openPagesIndex")?, unread: or(json, "unread", false)? })
        };
        let category = |value: &Value| {
            let json = object(value);
            Ok(CategoryMark {
                entries: map(json, "entryStates", entry)?,
                scroll: [need(json, "scrollX")?, need(json, "scrollY")?],
                zoom: need(json, "targetZoom")?,
                open_entry: json::maybe_id(json, "openEntry")?,
                open_page: or(json, "openPagesIndex", 0)?,
                unread: or(json, "unread", false)?,
            })
        };
        let book = |value: &Value| -> Result<BookMark> {
            let json = object(value);
            Ok(BookMark {
                categories: map(json, "categoryStates", category)?,
                open_category: json::maybe_id(json, "openCategory")?,
                open_page: or(json, "openPagesIndex", 0)?,
                bookmarks: json::list(json, "bookmarks")?.iter().map(Address::from_json).collect::<Result<_>>()?,
                read_entries: set(json, "readEntries")?,
                read_categories: set(json, "readCategories")?,
                used_commands: map(json, "usedCommands", |uses| i32::read("usedCommands", uses))?,
                unlocked: map(json, "unlockTimestamps", |at| at.as_i64().ok_or_else(|| "Not a number".to_owned()))?,
            })
        };
        let books = object(value).iter().map(|(id, value)| Ok((ids::parse(id)?, book(value)?)));
        Ok(Marks { books: books.collect::<Result<_>>()? })
    }
}

/// How the game saves something.
pub fn to_tag(value: &Value) -> Tag {
    match value {
        Value::Null => Tag::End,
        Value::Bool(yes) => Tag::Byte(i8::from(*yes)),
        Value::Number(number) => match number.as_i64() {
            Some(number) => i32::try_from(number).map_or(Tag::Long(number), Tag::Int),
            None => Tag::Double(number.as_f64().unwrap_or(0.0).to_bits()),
        },
        Value::String(text) => Tag::String(text.as_str().into()),
        Value::Array(all) => Tag::List(all.iter().map(to_tag).collect()),
        Value::Object(json) => Tag::Compound(to_compound(json)),
    }
}

pub fn to_compound(json: &Object) -> Compound {
    json.iter().map(|(name, value)| (name.as_str().into(), to_tag(value))).collect()
}

pub fn from_tag(tag: &Tag) -> Value {
    match tag {
        Tag::End => Value::Null,
        Tag::Byte(number) => json!(*number != 0),
        Tag::Short(number) => json!(number),
        Tag::Int(number) => json!(number),
        Tag::Long(number) => json!(number),
        Tag::Float(bits) => json!(f32::from_bits(*bits)),
        Tag::Double(bits) => json!(f64::from_bits(*bits)),
        Tag::String(text) => json!(text.to_string_lossy()),
        Tag::List(all) => all.iter().map(from_tag).collect(),
        Tag::Compound(fields) => from_compound(fields),
        Tag::ByteArray(all) => json!(all),
        Tag::IntArray(all) => json!(all),
        Tag::LongArray(all) => json!(all),
    }
}

pub fn from_compound(fields: &Compound) -> Value {
    Value::Object(fields.iter().map(|(name, tag)| (name.to_string_lossy(), from_tag(tag))).collect())
}

/// `BookVisualStateManager`: only the player themselves gets to know it.
pub static MARKS: OwnerAttachmentType<Marks> = OwnerAttachmentType::new(
    ids::ID,
    "book_states",
    Marks::default,
    AttachmentCodec {
        encode: |marks| Ok(to_compound(object(&marks.to_json()))),
        decode: |saved| Marks::from_json(&from_compound(saved)).map_err(|_| AttachmentError::Decode),
    },
)
.copy_on_death();

/// `ResearchStateManager`.
pub static RESEARCH: OwnerAttachmentType<crate::research::state::State> = OwnerAttachmentType::new(
    ids::ID,
    "research",
    crate::research::state::State::default,
    AttachmentCodec {
        encode: |state| Ok(to_compound(object(&state.to_json()))),
        decode: |saved| {
            crate::research::state::State::from_json(&from_compound(saved)).map_err(|_| AttachmentError::Decode)
        },
    },
)
.copy_on_death();

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_comes_back_from_the_save() {
        let mut marks = Marks::default();
        marks.entry("a:book", "a:category", "a:entry").open_page = 4;
        marks.entry("a:book", "a:category", "a:entry").unread = true;
        let category = marks.category("a:book", "a:category");
        (category.scroll, category.open_entry) = ([1.5, -20.25], Some("a:entry".to_owned()));
        category.open_page = 2;
        let book = marks.book("a:book");
        book.open_category = Some("a:category".to_owned());
        book.bookmarks.push(Address::exactly("a:book", Some("a:category"), Some("a:entry"), 2));
        book.read_entries.insert("a:entry".to_owned());
        book.used_commands.insert("a:command".to_owned(), 3);
        book.unlocked.insert("a:entry".to_owned(), 1_798_000_000_000);
        let saved = to_compound(object(&marks.to_json()));
        assert_eq!(Marks::from_json(&from_compound(&saved)), Ok(marks));
    }

    #[test]
    fn a_place_stays_until_the_server_knows_another() {
        let mut old = Marks::default();
        old.category("a:b", "a:c").scroll = [1.0, 2.0];
        let mut mine = old.clone();
        mine.category("a:b", "a:c").scroll = [5.0, 6.0];
        let mut new = old.clone();
        new.entry("a:b", "a:c", "a:e").unread = true;
        mine.follow(&old, &new);
        assert_eq!(mine.category_seen("a:b", "a:c").scroll, [5.0, 6.0]);
        assert!(mine.is_unread("a:b", "a:c", Some("a:e")));
        let old = new.clone();
        new.category("a:b", "a:c").scroll = [7.0, 8.0];
        mine.follow(&old, &new);
        assert_eq!(mine.category_seen("a:b", "a:c").scroll, [7.0, 8.0]);
    }

    #[test]
    fn commands_run_as_often_as_they_may() {
        let mut marks = Marks::default();
        assert!(marks.may_run("a:b", "a:c", 1));
        marks.book("a:b").used_commands.insert("a:c".to_owned(), 1);
        assert!(!marks.may_run("a:b", "a:c", 1) && marks.may_run("a:b", "a:c", -1));
    }
}
