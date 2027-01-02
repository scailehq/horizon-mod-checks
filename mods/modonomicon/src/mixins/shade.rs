// A structure on a page of a book is lit as things in Java's menus are, not only as blocks in the world.
fn shade(normal: Vec3) -> ::core::ops::ControlFlow<f32> {
    let in_the_world = |[x, y, z]: [f32; 3]| {
        let up = if y > 0.0 { 1.0 } else { 0.5 };
        (x * x * 0.6 + y * y * up + z * z * 0.8).min(1.0)
    };
    match ::mod_modonomicon::engine::face_shade(normal.to_array(), in_the_world) {
        Some(shade) => ::core::ops::ControlFlow::Break(shade),
        None => ::core::ops::ControlFlow::Continue(()),
    }
}
