// The places of an open chest have the same numbers, so it only answers while the extra slots are on the screen.
fn slot_stack(game: &Game<'_>, slot: usize) -> ::core::ops::ControlFlow<Option<ItemStack>> {
    if crate::game::remote::fnr_curios_playing::extra(slot).is_none()
        || crate::game::remote::fnr_curios_playing::shown(game).is_none()
    {
        return ::core::ops::ControlFlow::Continue(());
    }
    ::core::ops::ControlFlow::Break(crate::game::remote::fnr_curios_playing::seen(game, slot))
}
