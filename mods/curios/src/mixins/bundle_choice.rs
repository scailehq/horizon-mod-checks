// The original's window keeps what listens for bundles in a list of its own, which nobody asks: nothing in a bundle can be
// chosen in it.
fn bundle_choice(game: &Game<'_>) -> ::core::ops::ControlFlow<()> {
    if crate::game::remote::fnr_curios_playing::shown(game).is_some() {
        ::core::ops::ControlFlow::Break(())
    } else {
        ::core::ops::ControlFlow::Continue(())
    }
}
