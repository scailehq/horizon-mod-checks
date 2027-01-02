//! What the game itself has to know about an open book: whether the world stands still behind it, and what the narrator reads
//! aloud. Horizon asks a mod's own screen neither. The mixins `pausing`, `narrated` and `narrating` hand it this.
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, Ordering};

/// A button that can be used now.
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    pub name: String,
    pub hint: Option<String>,
    pub rect: [i32; 4],
    /// In the order Tab goes through them.
    pub order: i32,
    pub hovered: bool,
    pub focused: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Spoken {
    pub title: String,
    pub buttons: Vec<Said>,
}

static PAUSES: AtomicBool = AtomicBool::new(false);

thread_local! {
    static WANTED: Cell<bool> = const { Cell::new(false) };
    static LAST: RefCell<Option<Spoken>> = const { RefCell::new(None) };
    static KEYBOARD: Cell<bool> = const { Cell::new(false) };
}

/// `isPauseScreen` of the screen that is on top.
pub fn pauses() -> bool {
    PAUSES.load(Ordering::Relaxed)
}

pub(crate) fn set_pauses(pauses: bool) {
    PAUSES.store(pauses, Ordering::Relaxed);
}

/// `getLastInputType().isKeyboard()`, just before a book is drawn.
pub fn keyboard_used_last(keyboard: bool) {
    KEYBOARD.set(keyboard);
}

pub(crate) fn was_keyboard() -> bool {
    KEYBOARD.get()
}

/// The screen as it was just drawn. `narrating` is whether the narrator wants the next one.
pub fn take(narrating: bool) -> Option<Spoken> {
    WANTED.set(narrating);
    LAST.take()
}

/// The screen was drawn.
pub(crate) fn say(spoken: impl FnOnce() -> Spoken) {
    if WANTED.get() {
        LAST.set(Some(spoken()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_made_when_nobody_listens() {
        take(false);
        say(|| panic!("the narrator is off"));
        assert_eq!(take(true), None);
        say(Spoken::default);
        assert_eq!(take(true), Some(Spoken::default()));
    }
}
