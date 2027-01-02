// As the game's own, but for the color, and for faces of which only the back is seen: those get no size.
fn colored(m: Mat4, corners: [Vec3; 4], uv: [[f32; 2]; 4], color: u32) -> ProjectedQuad {
    let exact = corners.map(|corner| corner.to_array());
    let own = ::mod_modonomicon::engine::colored(exact, color);
    let mut pos = corners.map(|corner| m.transform_point3(corner));
    if ::mod_modonomicon::engine::faces_away(exact, color) {
        pos = [pos[0]; 4];
    }
    ProjectedQuad {
        depth: pos.iter().map(|at| at.z).sum::<f32>() / 4.0,
        corners: pos.map(|at| at.to_array()),
        uv,
        color: own.unwrap_or(color),
    }
}
