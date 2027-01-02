fn dragging(game: &mut Game<'_>) -> ::core::ops::ControlFlow<Option<DragView>> {
    match crate::game::remote::fnr_curios_playing::dragging(game) {
        Some(drag) => ::core::ops::ControlFlow::Break(drag.map(|(slots, left)| DragView { slots: slots.into_iter().collect(), left })),
        None => ::core::ops::ControlFlow::Continue(()),
    }
}
