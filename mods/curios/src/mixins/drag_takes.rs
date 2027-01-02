fn drag_takes(game: &mut Game<'_>, slot: usize, kind: i32, dragged: usize) -> ::core::ops::ControlFlow<bool> {
    match crate::game::remote::fnr_curios_playing::accepts(game, slot, kind, dragged) {
        Some(takes) => ::core::ops::ControlFlow::Break(takes),
        None => ::core::ops::ControlFlow::Continue(()),
    }
}
