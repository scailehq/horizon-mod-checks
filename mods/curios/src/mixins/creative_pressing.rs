fn creative_pressing(game: &mut Game<'_>, right: bool) -> ::core::ops::ControlFlow<()> {
    crate::game::native_hooks::fnr_curios_screen::destroys(game);
    if game.creative_inventory_open() && crate::game::native_hooks::fnr_curios_screen::press(game, right) {
        game.inv_clicks.skip_release();
        return ::core::ops::ControlFlow::Break(());
    }
    ::core::ops::ControlFlow::Continue(())
}
