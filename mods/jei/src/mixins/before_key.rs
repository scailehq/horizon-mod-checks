// The same before a key: the player may type in a box since the last frame.
fn before_key(game: &Game<'_>) {
    crate::game::native_hooks::fnr_jei_look::look(game);
}
