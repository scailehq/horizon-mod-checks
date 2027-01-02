// A click in the inventory while it shows the extra slots.
fn clicked(game: &mut Game<'_>, conn: u32, click: &play::ContainerClick) -> ::core::ops::ControlFlow<bool> {
    if crate::game::lan_crafting::fnr_curios_window::clicked(game, conn, click) { ::core::ops::ControlFlow::Break(true) } else { ::core::ops::ControlFlow::Continue(()) }
}
