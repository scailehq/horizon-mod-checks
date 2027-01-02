//! The hint under the name of an item that a book tells about, and the key that opens the book there: `client/gui/book/associated`.
use super::canvas::{Canvas, WHITE};
use super::mine::Base;
use super::room::{Go, word};
use crate::game::belongs;
use crate::i18n;
use crate::ids::ID;
use crate::item::{BOOK, BOOK_ID};
use crate::items::Associated;
use crate::marks::Address;
use crate::model::page::{Page, PageKind, Tab};
use crate::model::{Book, Entry, EntryKind, Icon, Pages, Words};
use crate::research::state::State;
use crate::shelf::{Shelf, Shows};
use mod_api::{ClientHost, Identifier, ItemKey, ItemStack, Text, TooltipElement, TooltipImage, TooltipImageSource};
use std::collections::HashMap;
use std::sync::Arc;

pub const KEY: &str = "open_associated_entry";
pub const DEFAULT_KEY: &str = "key.keyboard.left.alt";

const ICON: i32 = 16;
const GAP: i32 = 4;
const LINE: i32 = 9;
const TEXT_GAP: i32 = 2;
const BADGE: i32 = 8;
/// `max(ICON_SIZE, LINE_HEIGHT + TEXT_GAP + LINE_HEIGHT) + 2`.
const HIGH: i32 = 22;
/// So long after it was last seen, an item isn't under the mouse any more.
const FRESH: u64 = 250;

/// `AssociatedItemLookup.Association`.
#[derive(Clone, Debug)]
struct Place {
    book: Arc<Book>,
    entry: Arc<Entry>,
    /// -1 is the entry itself.
    page: i32,
    tab: Option<usize>,
}

impl Place {
    fn tab(&self) -> Option<&Arc<Tab>> {
        self.entry.tabs().get(self.tab?)
    }

    fn page(&self) -> Option<&Arc<Page>> {
        match self.tab {
            Some(_) => self.tab().map(|tab| &tab.page),
            None => self.entry.pages().get(usize::try_from(self.page).ok()?),
        }
    }

    fn items(&self) -> &[Associated] {
        self.page().map_or(&self.entry.associated, |page| &page.associated)
    }

    /// `canOpen`.
    fn can_open(&self, shelf: &Shelf, state: &State) -> bool {
        let Some(tab) = self.tab() else { return true };
        if self.book.pages != Pages::Double {
            return false;
        }
        let eyes = shelf.eyes(&self.book, state);
        let anchor = tab.anchor.as_ref().map(|anchor| self.entry.page_number(anchor));
        eyes.sees(&tab.page.condition)
            && eyes.sees(&tab.condition)
            && anchor.is_none_or(|page| page.is_some_and(|page| eyes.sees(&self.entry.pages()[page].condition)))
    }

    fn is_locked(&self, shelf: &Shelf, state: &State) -> bool {
        shelf.eyes(&self.book, state).shows(&self.entry) != Shows::Unlocked
    }

    /// `resolveTitle`.
    fn title(&self, host: &dyn ClientHost) -> Text {
        let say = |text: &Text| host.text_string(text).unwrap_or_default();
        let of = |words: &Words| match words {
            words if words.is_empty(&say) => None,
            Words::Key(key) | Words::Rendered { key, .. } => Some(word(key)),
            Words::Ready(text) => Some(text.clone()),
        };
        let title = self.page().and_then(|page| match &page.kind {
            PageKind::Empty | PageKind::Scholarship { .. } => None,
            PageKind::Recipe { second_title, .. } => of(&page.title).or_else(|| of(second_title)),
            _ => of(&page.title),
        });
        let mut title = title.unwrap_or_else(|| word(&self.entry.name));
        title.style.color = Some("white".to_owned());
        title
    }

    /// `resolveIcon`.
    fn icon(&self) -> Icon {
        let shown = self.page().and_then(|page| match &page.kind {
            PageKind::Spotlight { item } => item.stacks().first().cloned(),
            _ => None,
        });
        shown.map_or_else(|| self.entry.icon.clone(), |stack| Icon::Item(Some(stack)))
    }

    /// `openFromHover`.
    fn go(&self) -> Go {
        let (book, entry) = (&self.book.id, &self.entry);
        let address = Address::of(book, Some(&entry.category), Some(&entry.id), self.page.max(0));
        match self.tab {
            Some(tab) => Go::JumpToTab(address, tab),
            None => Go::Jump(address),
        }
    }
}

/// `AssociatedItemLookup`: every item that a book tells about.
#[derive(Default)]
struct Lookup {
    of: Arc<Shelf>,
    places: Vec<Place>,
    by_item: HashMap<ItemKey, Vec<usize>>,
    /// Those with a tag or a list of items, one by one: which place, and which of its items.
    others: Vec<(usize, usize)>,
}

impl Lookup {
    fn new(shelf: &Arc<Shelf>) -> Lookup {
        let mut lookup = Lookup { of: shelf.clone(), ..Lookup::default() };
        for book in &shelf.books {
            for entry in book.entries_in_order() {
                lookup.add(book, entry, -1, None);
                let EntryKind::Content { pages, tabs, .. } = &entry.kind else { continue };
                for page in 0..pages.len() {
                    lookup.add(book, entry, page as i32, None);
                }
                for (at, tab) in tabs.iter().enumerate() {
                    let page = tab.anchor.as_ref().and_then(|anchor| entry.page_number(anchor));
                    lookup.add(book, entry, page.unwrap_or(0) as i32, Some(at));
                }
            }
        }
        lookup
    }

    fn add(&mut self, book: &Arc<Book>, entry: &Arc<Entry>, page: i32, tab: Option<usize>) {
        let place = Place { book: book.clone(), entry: entry.clone(), page, tab };
        let at = self.places.len();
        if place.items().is_empty() {
            return;
        }
        for (number, item) in place.items().iter().enumerate() {
            match item {
                Associated::Stack(stack) => self.by_item.entry(stack.item()).or_default().push(at),
                Associated::Any(_) => self.others.push((at, number)),
            }
        }
        self.places.push(place);
    }

    /// The first page about it goes before every entry about it.
    fn find(&self, item: ItemKey, fits: &dyn Fn(&Associated) -> bool, can: &dyn Fn(&Place) -> bool) -> Option<&Place> {
        let named = self.by_item.get(&item).into_iter().flatten().map(|at| &self.places[*at]);
        let named = named.filter(|place| place.items().iter().any(fits));
        let others = self.others.iter().map(|(at, item)| (&self.places[*at], *item));
        let others = others.filter(|(place, item)| fits(&place.items()[*item])).map(|(place, _)| place);
        let mut entry = None;
        for place in named.chain(others).filter(|place| can(place)) {
            if place.page >= 0 {
                return Some(place);
            }
            entry = entry.or(Some(place));
        }
        entry
    }
}

/// `AssociatedEntryTooltip`.
struct Hint {
    title: Text,
    hint: Text,
    icon: Icon,
    badge: Option<ItemStack>,
}

/// With `AssociatedHoverTracker`.
#[derive(Default)]
pub struct Assoc {
    lookup: Lookup,
    hint: Option<Hint>,
    hovered: Option<ItemStack>,
    /// When its tooltip was last made.
    seen: u64,
    /// Since when the key is held.
    since: Option<u64>,
    /// The player has to let go of the key first.
    opened: bool,
}

fn is_same(a: &ItemStack, b: &ItemStack) -> bool {
    a.same_item(b) && a.same_components(b)
}

/// The key as the player set it, with what has to be held with it.
fn bound(host: &dyn ClientHost) -> Option<(String, u32)> {
    let bound = host.all_keybinds().into_iter().find(|bound| bound.owner == ID && bound.id == KEY)?;
    Some((bound.key, bound.modifiers))
}

/// `isOpenAssociatedEntryDown`.
fn is_held(host: &dyn ClientHost) -> bool {
    bound(host).is_some_and(|(key, _)| host.is_key_down(&key))
}

/// `getTranslatedKeyMessage`.
fn key_name(host: &dyn ClientHost) -> Text {
    let (key, with) = bound(host).unwrap_or_else(|| (DEFAULT_KEY.to_owned(), 0));
    let name = match host.translate(&key) {
        Some(_) => word(&key),
        None => Text::literal(key.rsplit('.').next().unwrap_or_default().to_uppercase()),
    };
    let with = [(2, "CTRL + "), (1, "SHIFT + "), (4, "ALT + ")].into_iter().filter(|held| with & held.0 != 0);
    let with: String = with.map(|held| held.1).collect();
    if with.is_empty() { name } else { Text::literal(with).append(name) }
}

impl Assoc {
    fn find(&mut self, host: &dyn ClientHost, base: &Base, stack: &ItemStack) -> Option<Place> {
        if !Arc::ptr_eq(&self.lookup.of, &base.shelf) {
            self.lookup = Lookup::new(&base.shelf);
        }
        let fits = |item: &Associated| belongs(host, item, stack);
        let can = |place: &Place| place.can_open(&base.shelf, &base.state);
        self.lookup.find(stack.item(), &fits, &can).cloned()
    }

    /// `holdHint`.
    fn hold(&self, host: &dyn ClientHost, base: &Base) -> Text {
        let total = u64::try_from(base.settings.associated_items_hold_duration_ms).unwrap_or(0);
        let since = self.since.filter(|_| !self.opened && is_held(host));
        let seconds = match since {
            Some(since) => {
                let left = total.saturating_sub(host.millis().saturating_sub(since));
                format!("{:.3}", left as f64 / 1000.0)
            }
            None => tenths(total),
        };
        Text::translate(i18n::ASSOCIATED_HOLD_TO_OPEN, vec![key_name(host), Text::literal(seconds)])
    }

    /// The tooltip of an item is being made: `onGatherComponents`.
    pub fn gather(&mut self, host: &dyn ClientHost, base: &Base, stack: &ItemStack, elements: &mut Vec<TooltipElement>) {
        if !self.hovered.as_ref().is_some_and(|before| is_same(before, stack)) {
            self.hovered = Some(stack.clone());
            (self.since, self.opened) = (None, false);
        }
        self.seen = host.millis();
        self.hint = None;
        let Some(place) = self.find(host, base, stack) else { return };
        // The picture needs an item whose tooltip we draw.
        let Some(book) = Identifier::parse(BOOK).ok().and_then(|id| host.item_key(&id)) else { return };
        let mut hint = match place.is_locked(&base.shelf, &base.state) {
            true => word(i18n::ASSOCIATED_LOCKED),
            false => self.hold(host, base),
        };
        hint.style.color = Some("gray".to_owned());
        let title = place.title(host);
        let badge = place.book.badge.clone().or_else(|| {
            let mut badge = ItemStack::of(book);
            badge.set(&BOOK_ID, place.book.id.clone()).ok()?;
            Some(badge)
        });
        let wide = [&title, &hint].map(|text| host.text_width(text).unwrap_or_default());
        let size = [(ICON + GAP + wide[0].max(wide[1]) + 2) as f32, HIGH as f32];
        let image = TooltipImage { source: TooltipImageSource::ItemPart(ItemStack::of(book)), size };
        elements.insert(elements.len().min(1), TooltipElement::Image(image));
        self.hint = Some(Hint { title, hint, icon: place.icon(), badge });
    }

    pub fn shows(&self) -> bool {
        self.hint.is_some()
    }

    pub fn draw(&self, canvas: &mut Canvas<'_>, [x, y]: [i32; 2]) {
        let Some(hint) = &self.hint else { return };
        let text_x = x + 1 + ICON + GAP;
        canvas.text(&hint.title, text_x, y + 1, WHITE, true);
        canvas.text(&hint.hint, text_x, y + 1 + LINE + TEXT_GAP, 0xFFAA_AAAA, true);
        let icon_y = y + (HIGH - ICON) / 2;
        canvas.icon(&hint.icon, x + 1, icon_y);
        if let Some(badge) = &hint.badge {
            canvas.push();
            canvas.shift((x + 1 + ICON - BADGE) as f32, (icon_y + ICON - BADGE) as f32);
            canvas.scale(BADGE as f32 / ICON as f32);
            canvas.item(badge, 0, 0);
            canvas.pop();
        }
        canvas.flush();
    }

    /// `onClientTick`: what to open.
    pub fn tick(&mut self, host: &dyn ClientHost, base: &Base) -> Option<Go> {
        let now = host.millis();
        let fresh = now.saturating_sub(self.seen) <= FRESH;
        // Nothing to look at the keys for.
        if !fresh && self.since.is_none() && !self.opened {
            return None;
        }
        if !is_held(host) {
            (self.since, self.opened) = (None, false);
            return None;
        }
        if !fresh || self.opened {
            return None;
        }
        let stack = self.hovered.clone()?;
        let since = *self.since.get_or_insert(now);
        if since == now || i128::from(now - since) < i128::from(base.settings.associated_items_hold_duration_ms) {
            return None;
        }
        let place = self.find(host, base, &stack).filter(|place| !place.is_locked(&base.shelf, &base.state));
        match place {
            Some(place) => {
                self.opened = true;
                Some(place.go())
            }
            None => {
                self.since = Some(now);
                None
            }
        }
    }
}

/// `%.1f` of seconds: half a tenth goes up.
fn tenths(millis: u64) -> String {
    let tenths = (millis + 50) / 100;
    format!("{}.{}", tenths / 10, tenths % 10)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_a_tenth_goes_up_as_in_java() {
        assert_eq!([0, 49, 50, 750, 1000, 10_000].map(tenths), ["0.0", "0.0", "0.1", "0.8", "1.0", "10.0"]);
    }
}
