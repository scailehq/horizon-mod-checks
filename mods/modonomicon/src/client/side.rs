//! The buttons at the side of a book, and the one that makes everything read.
use super::room::{Dressed, Go, Room, word};
use super::widget::{Look, Press, Widget, Widgets};
use crate::i18n;
use crate::looks::{self, Art};
use crate::network::Act;
use crate::research::data::Trigger;
use crate::shelf::Eyes;
use mod_api::Text;

/// One of them. The height of the pictures is always 20.
pub fn button(on: &Dressed, press: Press, icon: Art, [x, y]: [i32; 2], tip: &str) -> Widget {
    let nudge = if icon == looks::UNLOCKED_ICON { -5 } else { -4 };
    let look = Look::Side {
        background: on.looks.get(looks::COLLECTION),
        icon: on.looks.get(icon),
        wide: 44,
        nudge,
        overlap: 0,
    };
    Widget::new(press, [x, y, 44, 20], Text::literal(""), look).tipped(word(tip))
}

/// Search, bookmarks and what is new, from below to above, and the button to read everything.
pub fn all(widgets: &mut Widgets, on: &Dressed, [x, y]: [i32; 2], read_y: i32, overlap: i32) {
    let mut add = |mut widget: Widget| {
        if let Look::Side { overlap: under, .. } = &mut widget.look {
            *under = overlap;
        }
        widgets.add(widget);
    };
    add(button(on, Press::Search, looks::SEARCH_ICON, [x, y], i18n::OPEN_SEARCH));
    add(button(on, Press::Bookmarks, looks::BOOKMARKS_ICON, [x, y - 22], i18n::OPEN_BOOKMARKS));
    if on.book.show_recently_unlocked {
        add(button(on, Press::Unlocked, looks::UNLOCKED_ICON, [x, y - 44], i18n::OPEN_RECENTLY_UNLOCKED));
    }
    let mut read = button(on, Press::ReadAll, looks::SEARCH_ICON, [x, read_y], "");
    read.name = word(i18n::BUTTON_VIEWED_ONCE_RESEARCH);
    read.tip = None;
    add(read);
}

/// `hasVisibleResearchProgress` and `hasAnyResearchProgress`. The original asks for the same thing whatever the entry.
fn progress(room: &Room<'_>, on: &Dressed, eyes: &Eyes<'_>) -> [bool; 2] {
    let hooks = &room.shelf.research.hooks;
    let waits = hooks.iter().any(|hook| matches!(hook.trigger, Trigger::EntryViewedOnce(_)) && hook.waits(room.state));
    let any = waits && !on.book.entries.is_empty();
    [any && on.book.entries.values().any(|entry| eyes.sees_entry(entry)), any]
}

/// `ResearchProgressButton`: how it looks now, before it is drawn. `mouse` for what it says.
pub fn update(room: &Room<'_>, on: &Dressed, eyes: &Eyes<'_>, widgets: &mut Widgets, mouse: [i32; 2]) -> Option<Vec<Text>> {
    let read = widgets.all.iter_mut().find(|widget| widget.press == Press::ReadAll)?;
    let [visible, any] = progress(room, on, eyes);
    read.active = any;
    let hovered = super::canvas::holds(read.rect, mouse.map(|side| side as f32));
    let shift = room.shift();
    let art = match (shift, visible) {
        (true, _) => looks::READ_ALL,
        (_, true) => looks::READ_UNLOCKED,
        _ => looks::READ_NONE,
    };
    if let Look::Side { background, icon, .. } = &mut read.look {
        let empty = crate::model::theme::Sprite::empty();
        *background = if any { on.looks.get(looks::COLLECTION_GOLDEN) } else { empty.clone() };
        *icon = if any { on.looks.button(art, hovered) } else { empty };
    }
    let [first, last] = match (shift, visible) {
        (true, _) => {
            [i18n::BUTTON_VIEWED_ONCE_RESEARCH_TOOLTIP_ALL, i18n::BUTTON_VIEWED_ONCE_RESEARCH_TOOLTIP_SHIFT_WARNING]
        }
        (_, true) => [
            i18n::BUTTON_VIEWED_ONCE_RESEARCH_TOOLTIP_VISIBLE,
            i18n::BUTTON_VIEWED_ONCE_RESEARCH_TOOLTIP_SHIFT_INSTRUCTIONS,
        ],
        _ => [
            i18n::BUTTON_VIEWED_ONCE_RESEARCH_TOOLTIP_NONE,
            i18n::BUTTON_VIEWED_ONCE_RESEARCH_TOOLTIP_SHIFT_INSTRUCTIONS,
        ],
    };
    (any && hovered).then(|| vec![word(first), Text::literal(""), word(last)])
}

/// `ResearchProgressButton.onPress`.
pub fn read_all(room: &mut Room<'_>, on: &Dressed) {
    let [visible, any] = progress(room, on, &room.eyes(&on.book));
    let shift = room.shift();
    if visible && !shift || any && shift {
        room.go(Go::Tell(Act::ReadAll { book: on.id().to_owned(), hidden_too: shift }));
    }
}
