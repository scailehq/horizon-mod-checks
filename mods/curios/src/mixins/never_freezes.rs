fn never_freezes(game: &Game<'_>) -> ::core::ops::ControlFlow<bool> {
    if crate::game::native_hooks::fnr_curios_worn::never_freezes(game) { ::core::ops::ControlFlow::Break(true) } else { ::core::ops::ControlFlow::Continue(()) }
}
