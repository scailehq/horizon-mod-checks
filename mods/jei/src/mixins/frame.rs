// Before anything of a screen is drawn, JEI hears what only the game knows.
fn frame(game: &Game<'_>) {
    ::mod_jei::link::begin_frame();
    crate::game::native_hooks::fnr_jei_look::look(game);
}
