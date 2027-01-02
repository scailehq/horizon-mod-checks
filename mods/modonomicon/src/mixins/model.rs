fn model(direction: horizon_assets::model::Direction) -> ::core::ops::ControlFlow<[i32; 3]> {
    let side = horizon_core::geometry::Direction::ALL[direction as usize].normal();
    match ::mod_modonomicon::engine::side(side) {
        Some(toward) => ::core::ops::ControlFlow::Break(toward),
        None => ::core::ops::ControlFlow::Continue(()),
    }
}
