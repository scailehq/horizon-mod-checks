// An extra slot counts as one that a mod moved, so a click on it isn't one outside the window.
fn slot_place(game: &Game<'_>, slot: usize) -> ::core::ops::ControlFlow<Option<Option<(f32, f32)>>> {
    let Some(index) = crate::game::remote::fnr_curios_playing::extra(slot) else { return ::core::ops::ControlFlow::Continue(()) };
    let Some(shown) = crate::game::remote::fnr_curios_playing::shown(game) else { return ::core::ops::ControlFlow::Continue(()) };
    match shown.layout.places.get(index) {
        Some(place) => ::core::ops::ControlFlow::Break(Some(Some((place.x as f32, place.y as f32)))),
        None => ::core::ops::ControlFlow::Continue(()),
    }
}
