//! What JEI's changes inside the game (`src/game/`) and the mod itself tell each other. The game's
//! own code can't be reached from a hook, so both sides leave things here.
use mod_api::{FluidKey, ItemStack, TooltipElement, TooltipImage};
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, PoisonError};

/// The words below the mouse in the open chat, when they do something.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Said {
    /// The command a click runs.
    pub command: Option<String>,
    /// The item they show, as Minecraft writes it in JSON.
    pub item: Option<String>,
    /// Where they are: left, top, width and height.
    pub area: [i32; 4],
}

static TYPING: AtomicBool = AtomicBool::new(false);
static BOOK_TABS: AtomicU32 = AtomicU32::new(0);
static TOASTS: AtomicU32 = AtomicU32::new(0);
static TOASTS_NOW: AtomicU32 = AtomicU32::new(0);
static SAID: Mutex<Option<Said>> = Mutex::new(None);
static OPERATOR: Mutex<Option<bool>> = Mutex::new(None);
static PICK_UP: Mutex<Option<ItemStack>> = Mutex::new(None);

/// Whether the player types in a text box of the screen itself.
pub fn set_typing(typing: bool) {
    TYPING.store(typing, Ordering::Relaxed);
}
/// The same, for JEI: `isContainerTextFieldFocused`.
pub fn is_typing() -> bool {
    TYPING.load(Ordering::Relaxed)
}
/// Whether the game's option "Operator Items Tab" is on, or the player may use command blocks.
pub fn set_operator(operator: bool) {
    *OPERATOR.lock().unwrap_or_else(PoisonError::into_inner) = Some(operator);
}
/// The same, for JEI. The game says so in every frame, and None before the first one.
pub(crate) fn is_operator() -> Option<bool> {
    *OPERATOR.lock().unwrap_or_else(PoisonError::into_inner)
}
/// How many tabs hang on the open recipe book.
pub fn set_book_tabs(tabs: usize) {
    BOOK_TABS.store(tabs as u32, Ordering::Relaxed);
}
/// The same, for JEI.
pub(crate) fn book_tabs() -> i32 {
    BOOK_TABS.load(Ordering::Relaxed) as i32
}
/// Some pop-ups in the corner were drawn, so wide and so far down.
pub fn add_toasts([width, height]: [u32; 2]) {
    let [w, h] = unpack(TOASTS_NOW.load(Ordering::Relaxed));
    TOASTS_NOW.store(width.max(w) << 16 | height.max(h).min(0xFFFF), Ordering::Relaxed);
}
/// A frame begins: what the last one drew is known now.
pub fn begin_frame() {
    TOASTS.store(TOASTS_NOW.swap(0, Ordering::Relaxed), Ordering::Relaxed);
}
/// The room pop-ups take in the corner: `getToastsArea`.
pub(crate) fn toasts() -> [u32; 2] {
    unpack(TOASTS.load(Ordering::Relaxed))
}
fn unpack(size: u32) -> [u32; 2] {
    [size >> 16, size & 0xFFFF]
}
/// What is below the mouse in the chat.
pub fn set_said(said: Option<Said>) {
    *SAID.lock().unwrap_or_else(PoisonError::into_inner) = said;
}
/// The same, for JEI.
pub(crate) fn said() -> Option<Said> {
    SAID.lock().unwrap_or_else(PoisonError::into_inner).clone()
}
/// This goes on the mouse, in creative mode's inventory.
pub(crate) fn pick_up(stack: ItemStack) {
    *PICK_UP.lock().unwrap_or_else(PoisonError::into_inner) = Some(stack);
}
/// What is to go on the mouse, once.
pub fn take_pick_up() -> Option<ItemStack> {
    PICK_UP.lock().unwrap_or_else(PoisonError::into_inner).take()
}

/// What JEI asks the game beside an item's words.
#[derive(Clone, Copy, PartialEq)]
enum Whole {
    /// Nothing.
    No,
    /// Everything in the tooltip, with these flags: the advanced lines, and what only creative mode shows.
    Asked(bool, bool),
    /// The fluid that is in it.
    Fluid,
}
std::thread_local! {
    static WHOLE: Cell<Whole> = const { Cell::new(Whole::No) };
    static ANSWER: RefCell<Option<Vec<TooltipElement>>> = const { RefCell::new(None) };
    static FLUID: Cell<Option<FluidKey>> = const { Cell::new(None) };
}
/// Asks which fluid is in another mod's own item, such as a tank. `words` asks the game for the item's
/// words, and while it finds those, the game's side hears of this.
pub(crate) fn fluid_in(words: impl FnOnce()) -> Option<FluidKey> {
    WHOLE.set(Whole::Fluid);
    FLUID.take();
    words();
    WHOLE.set(Whole::No);
    FLUID.take()
}
/// Whether a fluid is asked for now. Only once for each time.
pub fn take_asked_fluid() -> bool {
    let asked = WHOLE.get() == Whole::Fluid;
    if asked {
        WHOLE.set(Whole::No);
    }
    asked
}
/// The game's answer.
pub fn answer_fluid(fluid: Option<FluidKey>) {
    FLUID.set(fluid);
}
/// Asks for an item's tooltip as the game itself would show it: with its pictures, and with what other
/// mods change just before it is shown. `words` asks the game for the words alone, and while it finds
/// those, the game's side (`game/images.rs`) hears of this. None: use the words.
pub(crate) fn whole_tooltip(advanced: bool, creative: bool, words: impl FnOnce() -> Option<Vec<TooltipElement>>) -> Option<Vec<TooltipElement>> {
    WHOLE.set(Whole::Asked(advanced, creative));
    ANSWER.take();
    let words = words();
    WHOLE.set(Whole::No);
    ANSWER.take().or(words)
}
/// Whether the whole tooltip is asked for now, and with which flags. Only once for each time.
pub fn take_asked_tooltip() -> Option<(bool, bool)> {
    let Whole::Asked(advanced, creative) = WHOLE.get() else { return None };
    WHOLE.set(Whole::No);
    Some((advanced, creative))
}
/// The game's answer.
pub fn answer_tooltip(elements: Vec<TooltipElement>) {
    ANSWER.set(Some(elements));
}

/// A picture in a tooltip: what it is, where it goes, and how large all of the tooltip is.
type Image = (TooltipImage, [f32; 2], [f32; 2]);
static IMAGES: Mutex<Vec<Image>> = Mutex::new(Vec::new());

/// This has to be drawn at the end of the frame.
pub(crate) fn add_image(image: Image) {
    IMAGES.lock().unwrap_or_else(PoisonError::into_inner).push(image);
}
/// The pictures that are to be drawn now.
pub fn take_images() -> Vec<Image> {
    std::mem::take(&mut IMAGES.lock().unwrap_or_else(PoisonError::into_inner))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pop_ups_count_from_the_next_frame() {
        begin_frame();
        add_toasts([160, 32]);
        add_toasts([210, 20]);
        begin_frame();
        assert_eq!(toasts(), [210, 32]);
        begin_frame();
        assert_eq!(toasts(), [0, 0]);
    }
}
