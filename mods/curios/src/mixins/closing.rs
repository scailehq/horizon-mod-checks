fn closing(game: &mut Game<'_>, conn: u32, window: Option<i32>) -> ::core::ops::ControlFlow<bool> {
    if crate::game::lan_crafting::fnr_curios_window::closing(game, conn, window) { ::core::ops::ControlFlow::Break(true) } else { ::core::ops::ControlFlow::Continue(()) }
}
