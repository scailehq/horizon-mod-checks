fn mark(color: u32, shade: f32) -> ::core::ops::ControlFlow<u32> {
    match ::mod_modonomicon::engine::mark(color, shade) {
        Some(color) => ::core::ops::ControlFlow::Break(color),
        None => ::core::ops::ControlFlow::Continue(()),
    }
}
