// The slots of the window: the inventory's own and then the extra ones.
fn shown_slots(game: &Game<'_>) -> ::core::ops::ControlFlow<Vec<usize>> {
    let Some(shown) = crate::game::remote::fnr_curios_playing::shown(game) else { return ::core::ops::ControlFlow::Continue(()) };
    let first = crate::game::remote::fnr_curios_playing::FIRST;
    ::core::ops::ControlFlow::Break((0..36).chain(100..104).chain([200]).chain(560..565).chain(first..first + shown.layout.places.len()).collect())
}
