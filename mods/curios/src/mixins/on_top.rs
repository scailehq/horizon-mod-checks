fn on_top(game: &mut Game<'_>, batch: &mut HudBatch) -> ::core::ops::ControlFlow<()> {
    if crate::game::native_hooks::fnr_curios_screen::on_top(game, batch) { ::core::ops::ControlFlow::Break(()) } else { ::core::ops::ControlFlow::Continue(()) }
}
