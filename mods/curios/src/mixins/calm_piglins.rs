fn calm_piglins(game: &Game<'_>) -> ::core::ops::ControlFlow<bool> {
    if crate::game::native_hooks::fnr_curios_worn::calms_piglins(game) { ::core::ops::ControlFlow::Break(true) } else { ::core::ops::ControlFlow::Continue(()) }
}
