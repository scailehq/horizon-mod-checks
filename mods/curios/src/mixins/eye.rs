fn eye(game: &Game<'_>, batch: &HudBatch, x: f32, y: f32) -> ::core::ops::ControlFlow<Option<usize>> {
    if crate::game::native_hooks::fnr_curios_screen::on_an_eye(game, batch, x, y) { ::core::ops::ControlFlow::Break(None) } else { ::core::ops::ControlFlow::Continue(()) }
}
