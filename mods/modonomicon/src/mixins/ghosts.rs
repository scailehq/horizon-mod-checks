// Draws what stands in the world without being there, `PreviewBlockRenderer` and `PreviewBlockEntityRenderer`.
fn ghosts(game: &mut Game<'_>, camera: DVec3, out: &mut Vec<Vertex>) {
    use super::native_block_entity_draw::{BlockEntityDraw, place_turning};
    use ::mod_modonomicon::engine::{Look, far_first, shade};
    use crate::game::api_values::TryIntoEngine;
    let ghosts = ::mod_modonomicon::engine::ghosts();
    if ghosts.is_empty() {
        return;
    }
    let (mut blocks, mut entities) = (Vec::new(), Vec::new());
    for ghost in ghosts {
        let Ok(state) = ghost.state.try_into_engine(&()) else { continue };
        let shift = (DVec3::from(ghost.at.map(f64::from)) - camera).as_vec3();
        let out = if matches!(ghost.look, Look::Model { late: false, .. }) { &mut blocks } else { &mut entities };
        let first = out.len();
        match ghost.look {
            Look::Model { size, late } => {
                // The original always takes the first look of a block that has several.
                let Ok(models) = game.pack.render.model_catalog.collect_seeded(state, 0) else { continue };
                // Plants stand in the middle of their place: the original loses the bit that they are moved in a world.
                let place = Mat4::from_translation(shift + 0.5)
                    * Mat4::from_scale(Vec3::splat(size))
                    * Mat4::from_translation(Vec3::splat(-0.5));
                for face in models.iter().flat_map(|(_, model)| &model.faces) {
                    let quad = &face.quad;
                    let sprite = game.pack.layer_names.get(&face.layer).and_then(|name| game.gui.atlas.sprites.get(name));
                    let Some(sprite) = sprite else { continue };
                    let side = quad.shade.then(|| quad.shade_direction_override.unwrap_or(quad.facing) as u8);
                    let gray = shade(side, game.nether_lighting());
                    let mut color = horizon_client::hud_layout::abgr(quad.color.map_or(u32::MAX, |color| color as u32));
                    if let Some(tint) = game.block_tint_color(state, quad.tint_index, ghost.at) {
                        color = horizon_client::hud_layout::multiply(color, horizon_client::mobs::render::abgr(tint));
                    }
                    let normal = if late {
                        // Beds and signs were drawn as chests are: from both sides, each with the light that it gets.
                        let [one, two, three, _] = quad.positions.map(|at| place.transform_point3(Vec3::from_array(at)));
                        let [x, y, z] = ((two - one).cross(three - two).normalize_or_zero() * 127.0).round().to_array();
                        [x as i8, y as i8, z as i8, -127]
                    } else {
                        color = horizon_client::hud_layout::multiply(color, 0xFF00_0000 | gray << 16 | gray << 8 | gray);
                        crate::mesher::CULL_BACK
                    };
                    for (at, [u, v]) in quad.positions.into_iter().zip(quad.uv) {
                        out.push(Vertex {
                            pos: place.transform_point3(Vec3::from_array(at)).to_array(),
                            uv: [sprite.u0 + u * (sprite.u1 - sprite.u0), sprite.v0 + v * (sprite.v1 - sprite.v0)],
                            layer: 0,
                            color,
                            light: 0xF0F0,
                            normal,
                            glint_uv: [0.0; 2],
                        });
                    }
                }
            }
            Look::Entity { .. } if game.res.facts().get(state).name.ends_with("_banner") => {
                // The game's own way for a block without a place keeps a banner still.
                let scene = block_entity_render::Scene {
                    camera: DVec3::ZERO,
                    spyglass_outline: false,
                    orientation: glam::Quat::IDENTITY,
                    anim: &|_, _| block_entity_render::BlockAnim::default(),
                    texts: None,
                    partial: game.clock.fraction() as f32,
                    game_time: game.world.game_time,
                    max_y: game.world.shape.max_y() - 1,
                    world: &game.world,
                    sprites: &game.gui.atlas.sprites,
                    emissive: &game.gui.atlas.emissive,
                    translucent_sprites: &game.gui.atlas.translucent,
                    atlas_revision: game.gui.atlas.revision,
                    nether: game.nether_lighting(),
                    lid: &|_: [i32; 3]| 0.0,
                    sign: &|_| None,
                    sign_revision: None,
                    banner: &|_, _| {},
                    skull: &|_| None,
                    glyph: &|c| game.gui.atlas.glyph_cell(c),
                    glyphs: (game.gui.atlas.font.epoch(), horizon_client::lang::generation()),
                    font: Some(&game.gui.atlas.font),
                    dynamic_visible: None,
                    simple_from: 0,
                };
                let place = Mat4::from_translation(shift);
                game.res.block_entity_render().render_block(&scene, ghost.inside, state.0, place, 0xFF, out);
            }
            Look::Entity { kind } if kind.starts_with("minecraft:") => {
                game.special_block_model(state, Mat4::from_translation(shift), 0xFF, out);
            }
            Look::Entity { kind } => {
                let name = game.res.facts().get(state).name.clone();
                let entity = mod_api::ModBlockEntity::new(kind, Default::default());
                let lights = block_entity_render::diffuse_lights(game.nether_lighting());
                let time = game.animation_time();
                let mut draw = BlockEntityDraw::posed(
                    game.clock.fraction() as f32,
                    game.world.game_time,
                    block_entity_render::vertex_light(0xFF),
                    ghost.at,
                    Mat4::IDENTITY,
                    lights,
                    Vec::new(),
                )
                .animated(time);
                game.native_block_entity_submit(ghost.at, &name, state, &entity, &mut draw);
                let (drawn, turning) = draw.into_turning();
                place_turning(&drawn, &turning, time, shift, out);
            }
        }
        for vertex in &mut out[first..] {
            let alpha = (vertex.color >> 24) * u32::from(ghost.alpha) / 255;
            vertex.color = vertex.color & 0xFF_FFFF | alpha << 24;
        }
    }
    // The color of a banner lies on its cloth, and comes after everything else, `translucentModelSubmits`.
    let mut colors = Vec::new();
    for face in entities.as_chunks::<4>().0 {
        if face[0].layer & crate::gfx::BANNER_PATTERN != 0 {
            colors.extend_from_slice(face);
        }
    }
    entities.retain(|vertex| vertex.layer & crate::gfx::BANNER_PATTERN == 0);
    // First all blocks, then all chests and the like, each from far to near. They hide what is behind them that comes later.
    // The original does it after the particles that are seen through. Those are the only ones the game draws in this order
    // after water and glass, so ours pass as such.
    for mut all in [blocks, entities, colors] {
        far_first(all.as_chunks_mut::<4>().0, |vertex| vertex.pos);
        for vertex in &mut all {
            if vertex.layer & 0xFFFF == 0 {
                vertex.layer |= horizon_client::gfx::TRANSLUCENT_PARTICLE_OVERLAY;
            }
        }
        out.append(&mut all);
    }
}
