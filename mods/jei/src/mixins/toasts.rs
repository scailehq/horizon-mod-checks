fn toasts(game: &mut Game<'_>, batch: &mut HudBatch, hidden: bool) -> ::core::ops::ControlFlow<()> {
    crate::game::native_hooks::fnr_jei_look::toasts(game, batch, |game, batch| game.draw_every_toast(batch, hidden))
}
