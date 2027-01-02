// The original's window forgets to leave the crafting result out of a double click.
fn gathers(game: &mut Game<'_>) -> ::core::ops::ControlFlow<bool> {
    if crate::game::remote::fnr_curios_playing::shown(game).is_some() { ::core::ops::ControlFlow::Break(true) } else { ::core::ops::ControlFlow::Continue(()) }
}
