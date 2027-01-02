// The body of the player of this window, with what else lets them walk on powder snow.
fn boots_of_mine(game: &mut Game<'_>, mod_boxes: &[::horizon_core::geometry::Aabb]) -> ::core::ops::ControlFlow<()> {
    if crate::game::native_hooks::fnr_curios_worn::my_boots(game, mod_boxes) {
        return ::core::ops::ControlFlow::Break(());
    }
    ::core::ops::ControlFlow::Continue(())
}
