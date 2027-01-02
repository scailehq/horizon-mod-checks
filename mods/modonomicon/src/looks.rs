//! `DefaultBookTheme`: the pictures of a book. A theme has its own, and the standard one's where it has none.
use crate::ids::{self, own};
use crate::model::Entry;
use crate::model::theme::{Buttons, Sprite, Theme};
use std::collections::HashSet;

/// Where a picture of a theme lies, and how big it is. A size of -1 is asked of the picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Art(pub &'static str, pub i32, pub i32);

macro_rules! arts {
    ($($name:ident = $path:literal, $width:literal, $height:literal;)*) => {
        $(pub const $name: Art = Art($path, $width, $height);)*
        const ARTS: &[Art] = &[$($name),*];
    };
}

arts! {
    DOUBLE_PAGE = "content/backgrounds/book/double_page_background", 272, 178;
    SINGLE_PAGE = "content/backgrounds/book/single_page_background", 145, 178;
    TAB_PAGE = "content/backgrounds/book/tab_page_background", 145, 178;
    TITLE_SEPARATOR = "content/decorations/book/title_separator", 110, 3;
    SCHOLARSHIP_SEPARATOR = "content/decorations/book/scholarship_separator", 112, 7;
    SCHOLARSHIP_ROW_LINE = "content/decorations/book/scholarship_row_line", 64, 3;
    SCHOLARSHIP_CHECK = "content/icons/book/scholarship_check", 10, 7;
    COMPLETE = "content/buttons/scholarship/complete_button_normal", 12, 10;
    COMPLETE_HOVER = "content/buttons/scholarship/complete_button_hover", 12, 10;
    COMPLETE_DISABLED = "content/buttons/scholarship/complete_button_disabled", 12, 10;
    LOCK = "content/icons/book/lock_icon", 16, 16;
    MARKER = "content/indicators/book/marker_indicator", 11, 11;
    CATEGORY = "content/buttons/category/category_button_normal", 44, 20;
    COLLECTION = "content/buttons/collection/collection_button_normal", 44, 20;
    COLLECTION_GOLDEN = "content/buttons/collection/collection_button_golden", 44, 20;
    SEARCH_ICON = "content/buttons/collection/search_icon", 16, 16;
    BOOKMARKS_ICON = "content/buttons/collection/show_bookmarks_icon", 16, 16;
    UNLOCKED_ICON = "content/buttons/collection/unlocked_icon", 16, 16;
    ADD_BOOKMARK_ICON = "content/buttons/collection/add_bookmarks_icon", 16, 16;
    REMOVE_BOOKMARK_ICON = "content/buttons/collection/remove_bookmarks_icon", 16, 16;
    TAB_RIGHT = "content/buttons/entry_tab/entry_tab_right", 44, 20;
    TAB_LEFT = "content/buttons/entry_tab/entry_tab_left", 44, 20;
    TAB_RIGHT_ACTIVE = "content/buttons/entry_tab/entry_tab_right_active", 44, 20;
    TAB_LEFT_ACTIVE = "content/buttons/entry_tab/entry_tab_left_active", 44, 20;
    SEARCH_FIELD = "content/fields/search/background", 99, 14;
    MEDIA_FRAME = "content/pages/media/frame", 106, 106;
    CRAFTING = "content/pages/recipes/crafting_recipe_background", 100, 62;
    CRAFTING_GRID = "content/pages/recipes/crafting_grid", 60, 60;
    CRAFTING_SLOT = "content/pages/recipes/crafting_slot", 22, 22;
    CRAFTING_ARROW = "content/pages/recipes/crafting_arrow", 9, 9;
    SHAPELESS = "content/pages/recipes/shapeless_icon", 11, 11;
    PROCESSING = "content/pages/recipes/processing_recipe_background", 96, 24;
    SMITHING = "content/pages/recipes/smithing_recipe_background", 96, 62;
    SPOTLIGHT = "content/pages/recipes/spotlight_slot", 66, 26;
    SMALL_LEFT_DOWN = "node/connections/small_curve_left_down", 30, 30;
    SMALL_RIGHT_DOWN = "node/connections/small_curve_right_down", 30, 30;
    SMALL_LEFT_UP = "node/connections/small_curve_left_up", 30, 30;
    SMALL_RIGHT_UP = "node/connections/small_curve_right_up", 30, 30;
    LARGE_LEFT_DOWN = "node/connections/large_curve_left_down", 60, 60;
    LARGE_RIGHT_DOWN = "node/connections/large_curve_right_down", 60, 60;
    LARGE_LEFT_UP = "node/connections/large_curve_left_up", 60, 60;
    LARGE_RIGHT_UP = "node/connections/large_curve_right_up", 60, 60;
    VERTICAL_LINE = "node/connections/vertical_line", 30, 31;
    HORIZONTAL_LINE = "node/connections/horizontal_line", 31, 30;
    UP_ARROW = "node/connections/up_arrow", 30, 30;
    DOWN_ARROW = "node/connections/down_arrow", 30, 30;
    RIGHT_ARROW = "node/connections/right_arrow", 30, 30;
    LEFT_ARROW = "node/connections/left_arrow", 30, 30;
    FRAME = "frame/frame", 140, 140;
    FRAME_TOP = "frame/top_overlay", -1, -1;
    FRAME_BOTTOM = "frame/bottom_overlay", -1, -1;
    FRAME_LEFT = "frame/left_overlay", -1, -1;
    FRAME_RIGHT = "frame/right_overlay", -1, -1;
}

/// A button's pictures: the usual one, and the one under the mouse.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ButtonArt(&'static str, &'static str, i32, i32);

macro_rules! buttons {
    ($($name:ident = $path:literal, $width:literal, $height:literal;)*) => {
        $(pub const $name: ButtonArt = ButtonArt(concat!($path, "_normal"), concat!($path, "_hover"), $width, $height);)*
        const BUTTONS: &[ButtonArt] = &[$($name),*];
    };
}

buttons! {
    UNREAD = "content/indicators/book/unread_indicator", 11, 11;
    NEXT_PAGE = "content/buttons/navigation/next_page_button", 18, 10;
    PREVIOUS_PAGE = "content/buttons/navigation/previous_page_button", 18, 10;
    SMALL_NEXT_PAGE = "content/buttons/navigation/small_next_page_button", 5, 7;
    SMALL_PREVIOUS_PAGE = "content/buttons/navigation/small_previous_page_button", 5, 7;
    BACK = "content/buttons/navigation/back_button", 18, 9;
    EXIT = "content/buttons/navigation/exit_button", 12, 12;
    VISUALIZE = "content/buttons/navigation/visualize_button", 11, 7;
    VISUALIZE_LAYERS = "content/buttons/navigation/visualize_layers_button", 11, 7;
    CATEGORY_UP = "content/buttons/category/category_scroll_up_button", 14, 10;
    CATEGORY_DOWN = "content/buttons/category/category_scroll_down_button", 14, 10;
    TAB_CLOSE = "content/buttons/entry_tab/tab_close_button", 12, 12;
    READ_ALL = "content/buttons/read/read_all_button", 16, 14;
    READ_NONE = "content/buttons/read/read_none_button", 16, 14;
    READ_UNLOCKED = "content/buttons/read/read_unlocked_button", 16, 14;
}

/// The pictures of one theme.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Looks {
    root: String,
    /// Those that the theme has itself.
    its: HashSet<&'static str>,
}

fn standard(path: &str) -> String {
    own(&format!("modonomicon/themes/default/{path}"))
}

impl Looks {
    /// `exists` is asked for files, as `modonomicon:textures/gui/sprites/a.png`.
    pub fn new(theme: &Theme, exists: impl Fn(&str) -> bool) -> Looks {
        let space = ids::namespace(&theme.id);
        let folder = format!("modonomicon/themes/{}/", ids::path(&theme.id));
        let paths = ARTS.iter().map(|art| art.0);
        let paths = paths.chain(BUTTONS.iter().flat_map(|button| [button.0, button.1]));
        let there = |path: &&str| exists(&format!("{space}:textures/gui/sprites/{folder}{path}.png"));
        Looks { its: paths.filter(there).collect(), root: format!("{space}:{folder}") }
    }

    fn name(&self, path: &str) -> String {
        if self.its.contains(path) { format!("{}{path}", self.root) } else { standard(path) }
    }

    pub fn get(&self, art: Art) -> Sprite {
        Sprite::new(self.name(art.0), art.1, art.2)
    }

    pub fn button(&self, art: ButtonArt, hovered: bool) -> Sprite {
        Sprite::new(self.name(if hovered { art.1 } else { art.0 }), art.2, art.3)
    }

    /// `categoryButton`: the theme's data can name another one.
    pub fn category_button(&self, theme: &Theme) -> Buttons {
        let sprite = if theme.category_button.is_empty() { self.get(CATEGORY) } else { theme.category_button.clone() };
        Buttons::new(sprite.clone(), sprite)
    }

    /// `getEffectiveMarker`: the mark on an entry whose own condition isn't met yet.
    pub fn marker(&self, theme: &Theme, entry: &Entry) -> Sprite {
        match &entry.marker {
            _ if entry.marker_condition.is_none() => Sprite::empty(),
            own if !own.is_empty() => own.clone(),
            _ if !theme.marker.is_empty() => theme.marker.clone(),
            _ => self.get(MARKER),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::object;

    #[test]
    fn a_theme_uses_the_standard_pictures_for_what_it_lacks() {
        let theme = Theme::read(object(&serde_json::json!({ "id": "other:gold" }))).unwrap();
        let there = "other:textures/gui/sprites/modonomicon/themes/gold/frame/frame.png";
        let looks = Looks::new(&theme, |file| file == there);
        assert_eq!(looks.get(FRAME), Sprite::new("other:modonomicon/themes/gold/frame/frame", 140, 140));
        assert_eq!(
            looks.button(EXIT, true).id,
            "modonomicon:modonomicon/themes/default/content/buttons/navigation/exit_button_hover"
        );
    }
}
