fn shown_count(game: &Game<'_>) -> ::core::ops::ControlFlow<usize> {
    match crate::game::remote::fnr_curios_playing::shown(game) {
        Some(shown) => ::core::ops::ControlFlow::Break(46 + shown.layout.places.len()),
        None => ::core::ops::ControlFlow::Continue(()),
    }
}
