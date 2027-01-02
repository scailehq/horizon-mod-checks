fn clicking(game: &mut Game<'_>, ops: &[(Option<usize>, i32, Input)]) -> ::core::ops::ControlFlow<bool> {
    match crate::game::remote::fnr_curios_playing::click(game, ops) {
        Some(done) => ::core::ops::ControlFlow::Break(done),
        None => ::core::ops::ControlFlow::Continue(()),
    }
}
