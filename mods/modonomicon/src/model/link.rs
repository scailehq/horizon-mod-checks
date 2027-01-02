//! Links in a text to a place in a book, `BookLink`, `CommandLink` and `PatchouliLink`.
use super::Book;
use super::problem::Problems;
use crate::ids;
use crate::json::Result;
use std::sync::Arc;

/// Finds a book by its name.
pub type Books<'a> = &'a dyn Fn(&str) -> Option<Arc<Book>>;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Link {
    pub book: String,
    pub category: Option<String>,
    pub entry: Option<String>,
    pub page: Option<i32>,
    pub anchor: Option<String>,
}

/// `String.split` with one letter: empty pieces at the end are left out.
fn split(text: &str) -> Vec<&str> {
    let mut parts: Vec<&str> = text.split('/').collect();
    while parts.len() > 1 && parts.last() == Some(&"") {
        parts.pop();
    }
    // Java gives nothing at all for a text of only slashes.
    if text.starts_with('/') && parts == [""] {
        parts.clear();
    }
    parts
}

fn cut_end(text: &str) -> &str {
    text.strip_suffix('/').unwrap_or(text)
}

fn starts(text: &str, with: &str) -> bool {
    text.to_lowercase().starts_with(with)
}

/// `parseIdentifier`: with its namespace, or it is wrong.
fn full(value: &str, kind: &str, place: &str, text: &str) -> Result<String> {
    ids::strict(value)
        .map_err(|_| format!("Invalid {kind} id in {place}, expected fully qualified identifier: {text}"))
}

fn inside(book: &str, path: &str, kind: &str, text: &str) -> Result<String> {
    ids::parse(&format!("{}:{path}", ids::namespace(book))).map_err(|_| format!("Invalid {kind} path in link: {text}"))
}

fn blank(parts: &[&str]) -> bool {
    parts.first().is_none_or(|first| first.trim().is_empty())
}

impl Link {
    pub fn is(text: &str) -> bool {
        ["book://", "category://", "entry://"].iter().any(|start| starts(text, start))
    }

    pub fn read(from: Option<&str>, text: &str, books: Books, problems: &Problems) -> Result<Link> {
        if starts(text, "book://") {
            Link::to_book(&text["book://".len()..], books)
        } else if starts(text, "category://") {
            Link::to_category(from, &text["category://".len()..], books)
        } else if starts(text, "entry://") {
            Link::to_entry(from, &text["entry://".len()..], books, problems)
        } else {
            let known = "\"book://\", \"category://\" or \"entry://\"";
            Err(format!("Invalid book link, does not start with {known}: {text}"))
        }
    }

    fn to_book(text: &str, books: Books) -> Result<Link> {
        let book = full(text.split('/').next().unwrap_or_default(), "book", "link", text)?;
        match books(&book) {
            Some(_) => Ok(Link { book, ..Link::default() }),
            None => Err(format!("Invalid book link, book not found: {text}")),
        }
    }

    fn to_category(from: Option<&str>, text: &str, books: Books) -> Result<Link> {
        let wrong = |what: &str| format!("Invalid category link, {what}: {text}");
        let mut parts = split(cut_end(text));
        if blank(&parts) {
            return Err(wrong("expected category path"));
        }
        let book = if parts[0].contains(':') {
            if parts.len() < 2 {
                return Err(wrong("expected fully qualified book id and category path"));
            }
            full(parts.remove(0), "book", "link", text)?
        } else {
            from.ok_or_else(|| wrong("missing book context"))?.to_owned()
        };
        let found = books(&book).ok_or_else(|| wrong("book not found"))?;
        let category = inside(&book, &parts.join("/"), "category", text)?;
        if found.category(&category).is_none() {
            return Err(wrong("category not found in book"));
        }
        Ok(Link { book, category: Some(category), ..Link::default() })
    }

    fn to_entry(from: Option<&str>, text: &str, books: Books, problems: &Problems) -> Result<Link> {
        let wrong = |what: &str| format!("Invalid entry link, {what}: {text}");
        let (mut target, mut anchor, mut page) = (text, None, None);
        if let Some((before, after)) = target.rsplit_once('@') {
            anchor = Some(after.to_owned());
            target = cut_end(before);
        }
        if let Some((before, after)) = target.rsplit_once('#') {
            target = cut_end(before);
            match after.parse::<i32>() {
                Ok(number) => page = Some(number),
                Err(_) => problems.no_number(text, after),
            }
        }
        let mut parts = split(target);
        if blank(&parts) {
            return Err(wrong("expected entry path"));
        }
        let book = if parts[0].contains(':') {
            if parts.len() < 3 {
                return Err(wrong("expected fully qualified book id, category path and entry path"));
            }
            full(parts.remove(0), "book", "link", text)?
        } else {
            let from = from.ok_or_else(|| wrong("missing book context"))?;
            if parts.len() < 2 {
                return Err(wrong("expected category path and entry path"));
            }
            from.to_owned()
        };
        let found = books(&book).ok_or_else(|| wrong("book not found"))?;
        let path = parts.join("/");
        let category = inside(&book, &parts[..parts.len() - 1].join("/"), "category", text)?;
        if found.category(&category).is_none() {
            return Err(wrong("category not found in book"));
        }
        let id = inside(&book, &path, "entry", text)?;
        let entry = found.entry(&id).ok_or_else(|| wrong("entry not found in book"))?;
        if anchor.as_ref().is_some_and(|anchor| entry.page_number(anchor).is_none()) {
            return Err(wrong("anchor not found in entry"));
        }
        if page.is_some_and(|page| page < 0 || page as usize >= entry.pages().len()) {
            return Err(wrong("page number not found in entry"));
        }
        Ok(Link { book, category: Some(category), entry: Some(id), page, anchor })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CommandLink {
    pub book: String,
    pub command: String,
}

impl CommandLink {
    pub fn is(text: &str) -> bool {
        starts(text, "command://")
    }

    pub fn read(from: Option<&str>, text: &str, books: Books) -> Result<CommandLink> {
        if !CommandLink::is(text) {
            return Err(format!("Invalid command link, does not start with \"command://\": {text}"));
        }
        let text = &text["command://".len()..];
        let wrong = |what: &str| format!("Invalid command link, {what}: {text}");
        let (book, command) = match text.split_once('/') {
            Some((book, command)) => (full(book, "book", "link", text)?, command),
            None => {
                let from = from.ok_or_else(|| wrong("expected fully qualified book and command ids"))?;
                (from.to_owned(), text)
            }
        };
        let found = books(&book).ok_or_else(|| wrong("book not found"))?;
        let command = if command.contains(':') {
            full(command, "command", "link", text)?
        } else {
            ids::parse(&format!("{}:{command}", ids::namespace(&book)))
                .map_err(|_| format!("Invalid command id in link, expected identifier path: {text}"))?
        };
        if !found.commands.contains_key(&command) {
            return Err(wrong("command not found in book"));
        }
        Ok(CommandLink { book, command })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PatchouliLink {
    pub book: String,
    pub entry: String,
    pub page: i32,
}

impl PatchouliLink {
    pub fn is(text: &str) -> bool {
        starts(text, "patchouli://")
    }

    pub fn read(text: &str, problems: &Problems) -> Result<PatchouliLink> {
        if !PatchouliLink::is(text) {
            return Err(format!("Invalid patchouli link, does not start with \"patchouli://\": {text}"));
        }
        let text = &text["patchouli://".len()..];
        let (book, entry) = match text.split_once("//") {
            Some((book, entry)) => (full(book, "book", "patchouli link", text)?, entry),
            None => {
                full(text, "book", "patchouli link", text)?;
                return Err(format!("Invalid patchouli link, does not contain any entry id: {text}"));
            }
        };
        let Some(at) = entry.rfind('#') else {
            return Ok(PatchouliLink { book, entry: full(entry, "entry", "patchouli link", text)?, page: 0 });
        };
        // The original reads the number with its # still in front, which never works.
        let number = &entry[at..];
        let entry = full(cut_end(&entry[..at]), "entry", "patchouli link", text)?;
        problems.no_number(text, number);
        Ok(PatchouliLink { book, entry, page: 0 })
    }
}
