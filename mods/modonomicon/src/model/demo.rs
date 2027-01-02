//! `DemoRuntimeBookContent`: the original itself adds a category, an entry and a page to its demo book, to show other
//! mods how that is done. The book is only there when a data pack brings it.
use super::load::Files;
use crate::json::{self, Value, object};
use crate::log;
use serde_json::json;

const CATEGORY: &str = "modonomicon:runtime_demo";
const ENTRY: &str = "modonomicon:runtime_demo/runtime_entry";
const FEATURES: &str = "modonomicon:features";
const COMMAND: &str = "modonomicon:features/command";

fn page(id: &str, title: &str, text: &str) -> Value {
    json!({
        "type": "modonomicon:text", "id": id, "title": title, "text": text,
        "use_markdown_in_title": false, "show_title_separator": true,
    })
}

fn is(entry: &Value, id: &str) -> bool {
    json::id(object(entry), "id").is_ok_and(|other| other == id)
}

pub fn add(books: &mut [Files]) {
    let Some(book) = books.iter_mut().find(|book| book.id == "modonomicon:demo") else { return };
    let wrong = |why: String| log::error(&format!("{why} in book 'modonomicon:demo'"));
    if book.categories.iter().any(|(id, _)| id == CATEGORY) {
        wrong(format!("Cannot add runtime category '{CATEGORY}' because it already exists"));
    } else if book.entries.iter().any(|entry| is(entry, ENTRY)) {
        wrong(format!("Cannot add runtime category '{CATEGORY}' because contained entry '{ENTRY}' already exists"));
    } else {
        let category = json!({
            "name": "Runtime API Demo",
            "description": "This category was added on common setup using the runtime content API.",
            "sort_number": 500,
            "icon": "minecraft:lightning_rod",
        });
        let text = "This category and entry were added during common setup. Modonomicon queued them until the demo book \
                    was available.";
        book.categories.push((CATEGORY.to_owned(), category));
        book.entries.push(json!({
            "type": "modonomicon:content",
            "id": ENTRY,
            "category": CATEGORY,
            "name": "Runtime Entry",
            "description": "A demo entry registered through the runtime API.",
            "icon": "minecraft:writable_book",
            "x": 0, "y": 0,
            "pages": [page("runtime_category_intro", "Added at runtime", text)],
        }));
    }
    let entry = book.entries.iter_mut().find(|entry| {
        is(entry, COMMAND) && json::strict(object(entry), "category").is_ok_and(|category| category == FEATURES)
    });
    let Some(entry) = entry.and_then(Value::as_object_mut) else {
        return wrong(format!("Cannot add runtime page because entry '{COMMAND}' does not exist"));
    };
    if !json::id(entry, "type").is_ok_and(|kind| kind == "modonomicon:content") {
        return wrong(format!("Cannot add runtime page to entry '{COMMAND}'"));
    }
    let words = "This page was appended at runtime through Modonomicon's new batch API.";
    let pages = entry.entry("pages").or_insert_with(|| json!([]));
    if let Value::Array(pages) = pages {
        pages.push(page("runtime_api_demo", "Runtime API", words));
    }
}
