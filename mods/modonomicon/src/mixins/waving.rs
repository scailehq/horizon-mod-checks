// A banner in a structure on a page waves by the time of the world, as in the original. Our pages put nothing else in a frame.
fn waving(
    game: &Game<'_>,
    batch: &mut HudBatch,
    blocks: &SceneBlocks<'_, '_>,
    frame: &SceneFrame,
) -> ::core::ops::ControlFlow<Result<(), SceneError>> {
    let Some(partial) = ::mod_modonomicon::engine::page_time() else { return ::core::ops::ControlFlow::Continue(()) };
    let turned = glam::Mat4::from_rotation_x(-frame.view.pitch.to_radians()) * glam::Mat4::from_rotation_y(frame.view.yaw.to_radians());
    let toward = [-turned.x_axis.z, -turned.y_axis.z, -turned.z_axis.z];
    let mut structure = std::hash::DefaultHasher::new();
    for cell in blocks.cells {
        std::hash::Hash::hash(&(cell.pos, cell.state), &mut structure);
    }
    let structure = std::hash::Hasher::finish(&structure);
    if ::mod_modonomicon::engine::looks_at(toward, structure) {
        let mut faces = Vec::new();
        for cell in blocks.cells {
            let at = glam::Vec3::new(cell.pos[0] as f32, cell.pos[1] as f32, cell.pos[2] as f32);
            let Ok(models) = game.pack.render.model_catalog.collect_seeded(cell.state, 42) else { continue };
            for face in models.iter().flat_map(|(_, model)| &model.faces) {
                let bright = !face.quad.shade || face.quad.shade_direction_override == Some(horizon_assets::model::Direction::Up);
                let tinted = face.quad.tint_index >= 0;
                if bright || tinted {
                    let corners = face.quad.positions.map(|corner| (at + glam::Vec3::from_array(corner)).to_array());
                    faces.push((corners, ::mod_modonomicon::engine::Face { bright, tinted }));
                }
            }
        }
        ::mod_modonomicon::engine::tell_faces(structure, faces.into_iter());
    }
    let time = Some((game.world.game_time as u64, partial, [].as_slice()));
    ::core::ops::ControlFlow::Break(game.draw_scene_quads(batch, blocks, SceneFrame::new(frame.rect, frame.view), time, |_| {}))
}
