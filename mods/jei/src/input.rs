//! JEI's keys and what the player does with keys and mouse: `InternalKeyMappings` and `UserInput`.
use mod_api::{ClientHost, ClientModifiers, KeyConflictContext, KeyRegistration, Registrar, Text};
use std::collections::BTreeSet;
use std::sync::{Mutex, PoisonError};

/// JEI's id, as the owner of its keys.
pub const MOD: &str = "jei";
const SHIFT: u32 = 1;
const CONTROL: u32 = 2;
const ALT: u32 = 4;

macro_rules! keys {
    ($($name:ident = $id:literal, $category:literal, $key:literal, $modifiers:expr;)*) => {
        /// A key the player can choose.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Key { $($name,)* }
        /// Every key: its name, its group, and what it is at first. In the order Java lists them.
        const KEYS: &[(Key, &str, &str, &str, u32)] = &[$((Key::$name, $id, $category, $key, $modifiers),)*];
    };
}

const NONE: &str = "key.keyboard.unknown";
keys! {
    PreviousPage = "previousPage", "overlays", "key.keyboard.unknown", 0;
    NextPage = "nextPage", "overlays", "key.keyboard.unknown", 0;
    FocusSearch = "focusSearch", "overlays", "key.keyboard.f", CONTROL;
    ToggleBookmarkOverlay = "toggleBookmarkOverlay", "overlays", "key.keyboard.unknown", 0;
    ToggleOverlay = "toggleOverlay", "overlays", "key.keyboard.o", CONTROL;
    Bookmark = "bookmark", "mouse.hover", "key.keyboard.a", 0;
    MaxTransferRecipeBookmark = "maxTransferRecipeBookmark", "mouse.hover", "key.mouse.left", CONTROL;
    QuickMove = "quickMove", "mouse.hover", "key.mouse.left", SHIFT;
    ShareToChat = "shareToChat", "mouse.hover", "key.keyboard.unknown", 0;
    ShowRecipe = "showRecipe", "mouse.hover", "key.keyboard.r", 0;
    ShowRecipe2 = "showRecipe2", "mouse.hover", "key.mouse.left", 0;
    ShowUses = "showUses", "mouse.hover", "key.keyboard.u", 0;
    ShowUses2 = "showUses2", "mouse.hover", "key.mouse.right", 0;
    TransferRecipeBookmark = "transferRecipeBookmark", "mouse.hover", "key.mouse.left", SHIFT;
    ClearSearchBar = "clearSearchBar", "search", "key.mouse.right", 0;
    NextSearch = "nextSearch", "search", "key.keyboard.down", ALT;
    PreviousSearch = "previousSearch", "search", "key.keyboard.up", ALT;
    CheatItemStack = "cheatItemStack", "cheat.mode", "key.mouse.left", SHIFT;
    CheatItemStack2 = "cheatItemStack2", "cheat.mode", "key.mouse.middle", 0;
    CheatItemStackToInventory = "cheatItemStackToInventory", "cheat.mode", "key.mouse.left", ALT;
    CheatOneItem = "cheatOneItem", "cheat.mode", "key.mouse.left", 0;
    CheatOneItem2 = "cheatOneItem2", "cheat.mode", "key.mouse.right", 0;
    CheatOneItemToInventory = "cheatOneItemToInventory", "cheat.mode", "key.mouse.right", ALT;
    ToggleCheatMode = "toggleCheatMode", "cheat.mode", "key.keyboard.unknown", 0;
    ToggleCheatModeConfigButton = "toggleCheatModeConfigButton", "hover.config.button", "key.mouse.left", CONTROL;
    ToggleHideIngredientsWhenNotSearching = "toggleHideIngredientsWhenNotSearching", "hover.config.button", "key.mouse.right", CONTROL;
    ToggleEditMode = "toggleEditMode", "edit.mode", "key.keyboard.unknown", 0;
    ToggleHideIngredient = "toggleHideIngredient", "edit.mode", "key.mouse.left", CONTROL;
    ToggleWildcardHideIngredient = "toggleWildcardHideIngredient", "edit.mode", "key.mouse.right", CONTROL;
    CloseRecipeGui = "closeRecipeGui", "recipe.gui", "key.keyboard.escape", 0;
    MaxTransferRecipeGui = "maxTransferRecipeGui", "recipe.gui", "key.keyboard.unknown", 0;
    NextCategory = "nextCategory", "recipe.gui", "key.keyboard.page.down", SHIFT;
    NextRecipePage = "nextRecipePage", "recipe.gui", "key.keyboard.page.down", 0;
    PauseRecipeCycling = "pauseRecipeCycling", "recipe.gui", "key.keyboard.left.shift", 0;
    PreviousCategory = "previousCategory", "recipe.gui", "key.keyboard.page.up", SHIFT;
    PreviousRecipePage = "previousRecipePage", "recipe.gui", "key.keyboard.page.up", 0;
    RecipeBack = "recipeBack", "recipe.gui", "key.keyboard.backspace", 0;
    RecipeForward = "recipeForward", "recipe.gui", "key.keyboard.unknown", 0;
    TransferRecipeGui = "transferRecipeGui", "recipe.gui", "key.keyboard.unknown", 0;
    CopyRecipeId = "copy.recipe.id", "dev.tools", "key.keyboard.unknown", 0;
}

impl Key {
    fn row(self) -> &'static (Key, &'static str, &'static str, &'static str, u32) {
        &KEYS[self as usize]
    }
    /// Its name among JEI's keys.
    pub fn id(self) -> &'static str {
        self.row().1
    }
    /// The key and what must be held with it, now. None when it has no key.
    pub fn bound(self, host: &dyn ClientHost) -> Option<(String, ClientModifiers)> {
        host.mod_key(MOD, self.id()).filter(|(key, _)| !key.is_empty() && key != NONE)
    }
    /// `isUnbound`.
    pub fn is_unbound(self, host: &dyn ClientHost) -> bool {
        self.bound(host).is_none()
    }
    /// `getTranslatedKeyMessage`: what the player calls it, such as "CTRL + F".
    pub fn name(self, host: &dyn ClientHost) -> Text {
        let Some((key, modifiers)) = self.bound(host) else { return Text::translate(NONE, vec![]) };
        let name = key_name(&key);
        let held = modifiers.bits & 7;
        // One is all that Java's keys can have. Horizon's can have more.
        [(ALT, "ALT + "), (CONTROL, "CTRL + "), (SHIFT, "SHIFT + ")].into_iter().filter(|(bit, _)| held & bit != 0).fold(name, |name, (_, word)| Text::literal(word).append(name))
    }
    /// `isDown`, on any screen.
    pub fn is_down(self, host: &dyn ClientHost) -> bool {
        self.bound(host).is_some_and(|(key, needs)| {
            let held = host.modifiers().bits;
            let needs = needs.bits & 7;
            HELD.lock().unwrap_or_else(PoisonError::into_inner).is_down(&key, held) && if modifier(&key).is_some() && needs == 0 { true } else if needs == 0 { held & 7 == 0 } else { held & needs == needs }
        })
    }
}

/// What a key is at first, for tests. None when it has none.
#[cfg(test)]
pub fn default_of(id: &str) -> Option<(&'static str, u32)> {
    KEYS.iter().find(|key| key.1 == id && key.3 != NONE).map(|key| (key.3, key.4))
}

/// `KeyNameUtil.getKeyDisplayName`.
pub fn key_name(key: &str) -> Text {
    match key {
        "key.mouse.left" => return Text::translate("jei.key.mouse.left", vec![]),
        "key.mouse.right" => return Text::translate("jei.key.mouse.right", vec![]),
        _ => {}
    }
    match modifier(key) {
        Some(SHIFT) => Text::translate("jei.key.modifier.shift", vec![]),
        Some(CONTROL) => Text::translate("jei.key.modifier.control", vec![]),
        Some(_) => Text::translate("jei.key.modifier.alt", vec![]),
        None => {
            let last = key.rsplit('.').next().unwrap_or(key);
            Text::translate_with_fallback(key, last.to_uppercase(), vec![])
        }
    }
}

fn modifier(key: &str) -> Option<u32> {
    match key {
        "key.keyboard.left.shift" | "key.keyboard.right.shift" => Some(SHIFT),
        "key.keyboard.left.control" | "key.keyboard.right.control" => Some(CONTROL),
        "key.keyboard.left.alt" | "key.keyboard.right.alt" => Some(ALT),
        _ => None,
    }
}

/// Which keys are held while a screen is open: Horizon answers that only without a screen.
struct Held(BTreeSet<String>);
static HELD: Mutex<Held> = Mutex::new(Held(BTreeSet::new()));

impl Held {
    fn is_down(&self, key: &str, modifiers: u32) -> bool {
        if self.0.contains(key) {
            return true;
        }
        // A key that went down before the screen opened wasn't seen, but the game still says
        // that shift is held. Then it can be either of the two, unless the other one was seen.
        modifier(key).is_some_and(|bit| modifiers & bit != 0 && !self.0.iter().any(|other| modifier(other) == Some(bit)))
    }
}

/// A key or a mouse button (as its name) went down or up.
pub fn hold(key: &str, down: bool) {
    let mut held = HELD.lock().unwrap_or_else(PoisonError::into_inner);
    if down { held.0.insert(key.to_owned()); } else { held.0.remove(key); }
}
/// Nobody knows what is held any more: the screen changed.
pub fn forget_held() {
    HELD.lock().unwrap_or_else(PoisonError::into_inner).0.clear();
}

/// Tells the game about JEI's keys.
pub fn register(r: &mut dyn Registrar) {
    // Minecraft's list of keys sorts by name, and Horizon's keeps the order in which they come.
    let words: std::collections::HashMap<String, String> = mod_api::serde_json::from_str(include_str!("../assets/jei/lang/en_us.json")).unwrap_or_default();
    let mut keys: Vec<_> = KEYS.iter().collect();
    keys.sort_by_key(|key| (words.get(&format!("key.category.jei.{}", key.2)), words.get(&format!("key.jei.{}", key.1))));
    for &(key, id, category, default, modifiers) in keys {
        debug_assert!(KEYS[key as usize].0 == key);
        r.register_key_mapping(KeyRegistration::new(id, default).label(&format!("key.jei.{id}")).category(&format!("key.category.jei.{category}")).modifiers(ClientModifiers::new(modifiers)).context(KeyConflictContext::Gui));
    }
}

/// What was pressed.
#[derive(Clone, Debug, PartialEq)]
pub enum Pressed {
    /// A key, such as `key.keyboard.e`.
    Key(String),
    /// A mouse button: 0 left, 1 right, 2 middle.
    Mouse(i32),
}

/// A key or button the player pressed or let go: `UserInput`.
#[derive(Clone, Debug)]
pub struct Input {
    /// Which.
    pub pressed: Pressed,
    /// Shift, control and so on.
    pub modifiers: ClientModifiers,
    /// Where the mouse is.
    pub mouse: [f64; 2],
}

impl Input {
    /// `is`: whether this is one of JEI's keys.
    pub fn is(&self, host: &dyn ClientHost, key: Key) -> bool {
        let held = self.modifiers.bits;
        match &self.pressed {
            Pressed::Key(name) => host.key_mapping_matches(MOD, key.id(), name, held),
            Pressed::Mouse(button) => host.key_mapping_matches_mouse(MOD, key.id(), *button, held),
        }
    }
    /// Whether this is one of these.
    pub fn is_any(&self, host: &dyn ClientHost, keys: &[Key]) -> bool {
        keys.iter().any(|key| self.is(host, *key))
    }
    /// `isActiveAndMatchesAllowingExtraModifiers`.
    pub fn is_with_more(&self, host: &dyn ClientHost, key: Key) -> bool {
        key.bound(host).is_some_and(|(bound, needs)| {
            let needs = needs.bits & 7;
            bound == self.name() && (needs == 0 || self.modifiers.bits & needs == needs)
        })
    }
    /// The pressed key or button as the game names it.
    pub fn name(&self) -> String {
        match &self.pressed {
            Pressed::Key(name) => name.clone(),
            Pressed::Mouse(0) => "key.mouse.left".into(),
            Pressed::Mouse(1) => "key.mouse.right".into(),
            Pressed::Mouse(2) => "key.mouse.middle".into(),
            Pressed::Mouse(button) => format!("key.mouse.{}", button + 1),
        }
    }
    /// Whether this is one of Minecraft's own keys, such as `key.inventory`.
    pub fn is_vanilla(&self, host: &dyn ClientHost, key: &str) -> bool {
        host.all_keybinds().iter().any(|bound| bound.owner.is_empty() && bound.id == key && bound.key == self.name())
    }
    /// Whether nothing is held with it. JEI's own fixed keys need that.
    fn is_plain(&self) -> bool {
        self.modifiers.bits & 7 == 0
    }
    /// The left button.
    pub fn is_left(&self) -> bool {
        self.pressed == Pressed::Mouse(0) && self.is_plain()
    }
    /// The right button.
    pub fn is_right(&self) -> bool {
        self.pressed == Pressed::Mouse(1) && self.is_plain()
    }
    /// Whether this is a mouse button.
    pub fn is_mouse(&self) -> bool {
        matches!(self.pressed, Pressed::Mouse(_))
    }
    /// Whether this is this key, whatever is held with it.
    pub fn is_key(&self, key: &str) -> bool {
        matches!(&self.pressed, Pressed::Key(name) if name.strip_prefix("key.keyboard.") == Some(key))
    }
    /// Enter, on either side of the keyboard.
    pub fn is_enter(&self) -> bool {
        self.is_plain() && (self.is_key("enter") || self.is_key("keypad.enter"))
    }
    /// Tab.
    pub fn is_tab(&self) -> bool {
        self.is_plain() && self.is_key("tab")
    }
    /// Escape.
    pub fn is_escape(&self) -> bool {
        self.is_plain() && self.is_key("escape")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_held_key_is_known_on_a_screen() {
        let mut held = Held(BTreeSet::new());
        assert!(held.is_down("key.keyboard.left.shift", SHIFT));
        held.0.insert("key.keyboard.right.shift".into());
        assert!(!held.is_down("key.keyboard.left.shift", SHIFT));
        assert!(held.is_down("key.keyboard.right.shift", SHIFT));
        assert!(!held.is_down("key.keyboard.r", 0));
    }
    #[test]
    fn every_key_has_its_words() {
        let words: mod_api::serde_json::Value = mod_api::serde_json::from_str(include_str!("../assets/jei/lang/en_us.json")).unwrap();
        for (index, (key, id, category, ..)) in KEYS.iter().enumerate() {
            assert_eq!(*key as usize, index);
            assert!(words.get(format!("key.jei.{id}")).is_some(), "{id}");
            assert!(words.get(format!("key.category.jei.{category}")).is_some(), "{category}");
        }
        assert_eq!(KEYS.len(), 40);
    }
}
