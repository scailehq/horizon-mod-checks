// A creative player's inventory turns into the creative one, but this window doesn't.
fn other_window(game: &Game<'_>) -> ::core::ops::ControlFlow<bool> {
    if crate::game::remote::fnr_curios_playing::shown(game).is_some() { ::core::ops::ControlFlow::Break(false) } else { ::core::ops::ControlFlow::Continue(()) }
}
