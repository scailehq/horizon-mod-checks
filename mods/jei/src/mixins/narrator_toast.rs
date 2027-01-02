fn narrator_toast(game: &mut Game<'_>, batch: &mut HudBatch) -> ::core::ops::ControlFlow<()> {
    crate::game::native_hooks::fnr_jei_look::toasts(game, batch, |game, batch| game.draw_narrator_toast(batch))
}
