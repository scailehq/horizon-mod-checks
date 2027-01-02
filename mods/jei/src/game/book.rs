// The recipe book keeps what it shows to itself, so this is a part of its file: `crate::game::recipe_book::fnr_jei_book`.
use super::Game;

/// How many tabs hang on the open book.
pub fn tabs(game: &Game) -> usize {
    if game.active_book().is_some() { game.recipe_ui.view.tabs.len() } else { 0 }
}
