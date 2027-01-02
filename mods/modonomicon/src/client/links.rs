//! What a link in a text shows under the mouse, and what a click on it does: `BookTextInteraction.renderHover` and the
//! handlers of `entry/linkhandler`.
use super::canvas::Canvas;
use super::room::{Go, Room, word};
use super::tip::{self, Tip};
use crate::wrap;
use crate::i18n;
use crate::log;
use crate::marks::Address;
use crate::markdown::target;
use crate::model::link::{CommandLink, Link, PatchouliLink};
use crate::model::problem::Problems;
use crate::model::{Book, Entry};
use crate::network::Act;
use crate::viewer;
use mod_api::text::{TextClick, TextHover, TextStyle};
use mod_api::{ItemStack, Text};

/// `ItemLinkRenderer.isItemLink`.
fn is_item(place: &str) -> bool {
    place.to_lowercase().starts_with("item://")
}

/// The place of a link to somewhere in a book.
fn book_link(room: &Room<'_>, book: &Book, click: &TextClick) -> Option<Link> {
    let place = target(click).filter(|place| Link::is(place))?;
    let books = |id: &str| room.shelf.book(id).cloned();
    // It was looked at before: a wrong one never became a link.
    Link::read(Some(&book.id), &place, &books, &Problems::default()).ok()
}

/// Its page, by number or by name.
fn page_of(link: &Link, entry: &Entry) -> Option<usize> {
    match &link.anchor {
        Some(anchor) => entry.page_number(anchor),
        None => link.page.map(|page| page as usize),
    }
}

fn command_link(room: &Room<'_>, book: &Book, click: &TextClick) -> Option<CommandLink> {
    let TextClick::RunCommand(place) = click else { return None };
    let books = |id: &str| room.shelf.book(id).cloned();
    CommandLink::read(Some(&book.id), place, &books).ok()
}

fn painted(mut text: Text, color: &str) -> Text {
    text.style.color = Some(color.to_owned());
    text
}

/// What stands beside a link to something that the player hasn't found yet.
fn locked(old: &Text, info: &str, hint: &str, names: &[&str]) -> Text {
    let mut first = painted(word(info), "#FF0015");
    first.style.bold = Some(true);
    let name = |name: &&str| {
        let mut name = painted(word(name), "gray");
        name.style.italic = Some(true);
        name
    };
    let mut hint = painted(Text::translate(hint.to_owned(), names.iter().map(name).collect()), "white");
    hint.style.bold = Some(false);
    first.children.extend([Text::literal("\n"), hint]);
    Text::translate(i18n::HOVER_BOOK_LINK_LOCKED.to_owned(), vec![old.clone(), first])
}

/// The text of a link that can't be used now, or that says more with shift.
fn instead(room: &Room<'_>, book: &Book, entry: Option<&str>, click: &TextClick, old: &Text) -> Option<Text> {
    if let Some(link) = book_link(room, book, click) {
        let there = room.shelf.book(&link.book)?;
        let to = there.entry(link.entry.as_deref()?)?;
        let category = there.category(&to.category).map_or("", |category| &category.name);
        let eyes = room.eyes(there);
        if !eyes.sees_entry(to) {
            let (info, hint) = (i18n::HOVER_BOOK_ENTRY_LINK_LOCKED_INFO, i18n::HOVER_BOOK_ENTRY_LINK_LOCKED_INFO_HINT);
            return Some(locked(old, info, hint, &[category]));
        }
        let page = to.pages().get(page_of(&link, to)?)?;
        let (info, hint) = (i18n::HOVER_BOOK_PAGE_LINK_LOCKED_INFO, i18n::HOVER_BOOK_PAGE_LINK_LOCKED_INFO_HINT);
        return (!eyes.sees(&page.condition)).then(|| locked(old, info, hint, &[&to.name, category]));
    }
    let link = command_link(room, book, click)?;
    let command = room.shelf.book(&link.book)?.commands.get(&link.command)?;
    let runs = room.marks.may_run(&link.book, &link.command, command.max_uses) && entry.is_some();
    let new = (!runs).then(|| painted(word(i18n::HOVER_COMMAND_LINK_UNAVAILABLE), "red"));
    if !room.shift() {
        return new;
    }
    let mut new = new.unwrap_or_else(|| old.clone());
    new.children.extend([Text::literal("\n"), painted(Text::literal(command.command.clone()), "gray")]);
    Some(new)
}

/// `itemTooltip`. `on_link` when the item is behind a link in a text.
pub fn item_lines(room: &Room<'_>, stack: &ItemStack, on_link: bool) -> Vec<Text> {
    let mut lines = tip::of_item(room.host, stack);
    let is_there = viewer::is_there();
    if room.settings.show_recipe_lookup_hints && (is_there || on_link) {
        // Without a recipe viewer only links say what they would do.
        let mut hint = match is_there {
            true => painted(word(i18n::HOVER_ITEM_LINK_INFO), "green"),
            false => painted(word(i18n::HOVER_ITEM_LINK_INFO_NO_RECIPE_VIEWER), "red"),
        };
        hint.style.italic = Some(true);
        lines.extend([Text::literal(""), hint]);
    }
    lines
}

/// `renderHover`. `entry` is the one that the text belongs to.
pub fn hover(
    canvas: &mut Canvas<'_>,
    room: &Room<'_>,
    book: &Book,
    entry: Option<&str>,
    style: &TextStyle,
    mouse: [i32; 2],
) {
    let tip = match &style.hover {
        Some(TextHover::Text(old)) => {
            let new = style.click.as_ref().and_then(|click| instead(room, book, entry, click, old));
            let text = new.as_ref().unwrap_or(old);
            Tip::new(wrap::split(room.host, text, room.size[0]), mouse)
        }
        Some(TextHover::Item { id, count, components }) => {
            let Some(stack) = crate::items::hovered(room.host, id, *count, components.as_ref()) else { return };
            tip::gathered(canvas, item_lines(room, &stack, style.click.is_some()), mouse)
        }
        Some(TextHover::Entity { kind, id, name }) if room.host.gui_options().advanced_item_tooltips => {
            let mut lines: Vec<Text> = name.iter().map(|name| (**name).clone()).collect();
            let kind = Text::translate(format!("entity.{}", kind.replace(':', ".")), Vec::new());
            lines.push(Text::translate("gui.entity_tooltip.type".to_owned(), vec![kind]));
            let id = format!("{:016x}{:016x}", id[0], id[1]);
            let parts = [0..8, 8..12, 12..16, 16..20, 20..32].map(|part| &id[part]);
            lines.push(Text::literal(parts.join("-")));
            Tip::new(lines, mouse)
        }
        _ => return,
    };
    canvas.tooltip(tip);
}

/// Where a click happened.
pub struct Here<'a> {
    pub book: &'a Book,
    pub entry: Option<&'a str>,
    /// `pushCurrentToHistory`.
    pub place: Address,
    /// `closeForExternalNavigation`.
    pub leave: Go,
}

/// `LinkClickDispatcher.dispatch`: whether the click was for the text.
pub fn click(room: &mut Room<'_>, here: Here<'_>, style: &TextStyle) -> bool {
    let Some(click) = &style.click else { return false };
    if let Some(link) = book_link(room, here.book, click) {
        let Some(there) = room.shelf.book(&link.book).cloned() else { return true };
        let Some(entry) = link.entry.as_deref().and_then(|entry| there.entry(entry)) else {
            room.go(Go::Jump(Address::exactly(&link.book, link.category.as_deref(), None, 0)));
            return true;
        };
        let page = page_of(&link, entry);
        let is_open = {
            let eyes = room.eyes(&there);
            let page = page.and_then(|page| entry.pages().get(page));
            eyes.sees_entry(entry) && page.is_none_or(|page| eyes.sees(&page.condition))
        };
        if is_open {
            room.go(Go::Remember(here.place));
            let page = page.unwrap_or(0) as i32;
            room.go(Go::Jump(Address::exactly(&link.book, Some(&entry.category), Some(&entry.id), page)));
        }
        return true;
    }
    let place = target(click).unwrap_or_default();
    if PatchouliLink::is(&place) && !matches!(click, TextClick::RunCommand(_)) {
        // Patchouli isn't there to open its book, but the original closes this one before it finds out.
        room.go(here.leave);
        return true;
    }
    if is_item(&place) && !matches!(click, TextClick::RunCommand(_)) {
        if viewer::is_there() {
            let stack = place.get("item://".len()..).ok_or_else(String::new).and_then(crate::items::given);
            match stack.map(|stack| room.host.item_from_snbt(&stack)) {
                Ok(Some(stack)) => room.go(Go::Lookup { stack, uses: room.shift() }),
                _ => log::error(&format!("Failed to parse item link: {place}")),
            }
        }
        return true;
    }
    match click {
        TextClick::RunCommand(place) if CommandLink::is(place) => {
            run(room, &here, click);
            true
        }
        TextClick::RunCommand(_) => false,
        _ => {
            room.go(Go::Click(click.clone()));
            true
        }
    }
}

/// `CommandLinkHandler`.
fn run(room: &mut Room<'_>, here: &Here<'_>, click: &TextClick) {
    let Some(link) = command_link(room, here.book, click) else { return };
    let Some(book) = room.shelf.book(&link.book).cloned() else { return };
    let Some(command) = book.commands.get(&link.command) else { return };
    let Some(entry) = here.entry.filter(|entry| command.entries.iter().any(|allowed| allowed == entry)) else {
        log::warn(&format!(
            "Blocked command link: Command '{}' (book '{}') is not allowed outside of an entry or on entry '{}'",
            command.id,
            book.id,
            here.entry.unwrap_or("null")
        ));
        return;
    };
    if !room.marks.may_run(&book.id, &command.id, command.max_uses) {
        return;
    }
    room.go(Go::Tell(Act::ClickCommand {
        book: link.book.clone(),
        command: link.command.clone(),
        entry: Some(entry.to_owned()),
    }));
}
