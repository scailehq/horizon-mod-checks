fn pressing(game: &mut Game<'_>, right: bool) -> ::core::ops::ControlFlow<bool> {
    if crate::game::native_hooks::fnr_curios_screen::press(game, right) { ::core::ops::ControlFlow::Break(true) } else { ::core::ops::ControlFlow::Continue(()) }
}
