// The places are worked out anew when this number is another one.
fn slots_moved(game: &Game<'_>) -> ::core::ops::ControlFlow<Option<u64>> {
    use ::std::hash::{Hash, Hasher};
    let Some(shown) = crate::game::remote::fnr_curios_playing::shown(game) else { return ::core::ops::ControlFlow::Continue(()) };
    let mut hash = ::std::hash::DefaultHasher::new();
    for place in &shown.layout.places {
        (place.x, place.y).hash(&mut hash);
    }
    ::core::ops::ControlFlow::Break(Some(hash.finish()))
}
