fn moving_all(game: &mut Game<'_>, slot: usize, moved: &ItemStack) -> ::core::ops::ControlFlow<()> {
    if crate::game::remote::fnr_curios_playing::move_all(game, slot, moved) { ::core::ops::ControlFlow::Break(()) } else { ::core::ops::ControlFlow::Continue(()) }
}
