fn has_already(game: &Game<'_>, filled: &ItemStack) -> ::core::ops::ControlFlow<()> {
    if game.creative && crate::game::native_hooks::fnr_curios_worn::has_already(game, filled) {
        return ::core::ops::ControlFlow::Break(());
    }
    ::core::ops::ControlFlow::Continue(())
}
