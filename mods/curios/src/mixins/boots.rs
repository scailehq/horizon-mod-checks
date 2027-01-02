fn boots() -> ::core::ops::ControlFlow<bool> {
    if crate::game::native_hooks::fnr_curios_worn::walks() { ::core::ops::ControlFlow::Break(true) } else { ::core::ops::ControlFlow::Continue(()) }
}
