fn background(value: (), game: &Game<'_>, batch: &mut HudBatch) {
    crate::game::native_hooks::fnr_curios_screen::background(game, batch);
    value
}
