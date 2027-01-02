//! A structure on a page, turning slowly: `GuiMultiblockRenderer`.
use super::canvas::Canvas;
use super::room::Room;
use crate::engine;
use crate::game::Game;
use crate::multiblock::{Multiblock, Rotation};
use mod_api::{BlockState, ClientHost, Host, HostBlockStates, Identifier, Scene, SceneBlock, SceneBlockEntity, SceneView};
use std::collections::HashMap;

/// `Lighting.Entry.ITEMS_3D` and `ENTITY_IN_UI`: where the two lamps of the game's menus stand, seen from the front.
const LAMPS: [[f32; 3]; 2] = [[-0.933_439_3, -0.262_694_72, -0.244_300_16], [-0.103_571_36, -0.976_606_84, 0.188_446_43]];
const LAMPS_AFTER_AN_ANIMAL: [[f32; 3]; 2] = [[0.140_028, -0.700_14, 0.700_14], [-0.196_116_14, -0.980_580_7, 0.0]];

/// The same lamps, seen by the structure itself when it is turned this far.
fn lamps(yaw: f32, pitch: f32, lamps: [[f32; 3]; 2]) -> [[f32; 3]; 2] {
    let (sin_x, cos_x) = pitch.to_radians().sin_cos();
    let (sin_y, cos_y) = yaw.to_radians().sin_cos();
    lamps.map(|[x, y, z]| {
        let (y, z) = (y * cos_x - z * sin_x, y * sin_x + z * cos_x);
        [z * sin_y - x * cos_y, -y, -x * sin_y - z * cos_y]
    })
}

/// What the game draws beside the model of a block, for a block that nobody put anything in.
pub fn entity_of(host: &dyn Host, state: BlockState) -> Option<Identifier> {
    let states = host.block_states();
    // Horizon has no type for a few of the game's own blocks, such as a decorated pot, but it draws them.
    let nameless = || (states.has_block_entity(state) == Some(true)).then(|| "minecraft:decorated_pot".to_owned());
    Identifier::parse(&states.block_entity_type(state).or_else(nameless)?).ok()
}

/// `getBlockTint`: grass and leaves are as green as at the same place in the world.
fn colors(host: &dyn ClientHost, blocks: &[SceneBlock]) -> HashMap<[i32; 3], u32> {
    const MOST: i32 = 4;
    let mut which: HashMap<BlockState, Option<i32>> = HashMap::new();
    let mut color = |block: &SceneBlock| {
        let of = |index: &i32| host.block_tint_color(block.state, *index, block.pos);
        let index = *which.entry(block.state).or_insert_with(|| (0..MOST).find(|index| of(index).is_some()));
        Some((block.pos, of(&index?)?))
    };
    blocks.iter().filter_map(&mut color).collect()
}

/// How big a block is, `BookMultiblockPageRenderer.renderMultiblock`.
fn scale([x, y, z]: [i32; 3]) -> f32 {
    let across = ((x * x + z * z) as f64).sqrt() as f32;
    (90.0 / across.max(1.0)).min(90.0 / (y as f32).max(1.0))
}

/// Java puts the middle of its height below the middle of the frame, by how deep the structure is. This is the point that
/// then is in the middle.
fn middle([x, y, z]: [i32; 3]) -> [f32; 3] {
    let [x, y, z] = [x, y, z].map(|side| side as f32);
    [x / 2.0, (y / 2.0 - z / 4.0 + 0.5) / 30f32.to_radians().cos(), z / 2.0]
}

/// Draws `shown` in a frame of `side` dots at a place of the page, `ticks` after the page was opened.
pub fn draw(canvas: &mut Canvas<'_>, room: &Room<'_>, shown: &Multiblock, [x, y]: [i32; 2], side: i32, ticks: i32) {
    let host = canvas.host;
    let blocks = shown.stand([0; 3], Rotation::None, true, true).into_iter().filter_map(|spot| {
        let state = spot.matcher.shown(room.clock.ticks, &Game(host))?;
        let entity = entity_of(host, state).map(|kind| SceneBlockEntity::new(kind, Default::default()));
        // Full bright: menus have a light of their own, whatever the place in the world is like.
        Some(SceneBlock::new(spot.at, state, entity))
    });
    let blocks: Vec<SceneBlock> = blocks.collect();
    let colors = colors(host, &blocks);
    let scene = Scene::new(blocks);
    // The original adds the whole part of a tick to the half step of each tick, so it trembles a little.
    let time = ticks as f32 * 0.5 + if room.shift() { 0.0 } else { room.clock.partial };
    let view = SceneView::new(middle(shown.size), (time + 45.0) % 360.0, 30.0, scale(shown.size));
    // Java leaves the lamps as whatever was drawn before put them.
    let seen = if canvas.animal { LAMPS_AFTER_AN_ANIMAL } else { LAMPS };
    let [left, top] = canvas.on_screen([x as f32, y as f32]);
    canvas.flush();
    let rect = [left, top, left + side as f32, top + side as f32];
    let lit = engine::Lit::new(lamps(view.yaw, view.pitch, seen), colors, room.clock.partial);
    let done = canvas.draw.draw_scene(rect, &scene, view);
    drop(lit);
    if let Err(why) = done {
        crate::log::error(&format!("The structure '{}' can't be drawn: {why:?}", shown.id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The same steps as in Java, for one point: `[right, down]` from the middle of the frame, in blocks.
    fn java([sx, sy, sz]: [i32; 3], [x, y, z]: [f32; 3], time: f32) -> [f32; 2] {
        let [sx, sy, sz] = [sx, sy, sz].map(|side| side as f32);
        let (off_x, off_z) = (-sx / 2.0, -sz / 2.0 + 1.0);
        let turn = |angle: f32, [x, y, z]: [f32; 3]| {
            let (sin, cos) = angle.to_radians().sin_cos();
            [x * cos + z * sin, y, -x * sin + z * cos]
        };
        let [x, y, z] = turn(time, turn(45.0, [x + off_x, y, z - 1.0 + off_z]));
        let [x, y, z] = [x - off_x, y, z - off_z];
        let (sin, cos) = (-30f32).to_radians().sin_cos();
        let [x, y] = [x, y * cos - z * sin];
        [-x + sx / 2.0, -y + sy / 2.0]
    }

    /// Horizon's `scene_matrix`.
    fn ours(size: [i32; 3], point: [f32; 3], time: f32) -> [f32; 2] {
        let at = middle(size);
        let [x, y, z]: [f32; 3] = std::array::from_fn(|axis| point[axis] - at[axis]);
        let (sin, cos) = (time + 45.0).to_radians().sin_cos();
        let [x, z] = [x * cos + z * sin, -x * sin + z * cos];
        let (sin, cos) = (-30f32).to_radians().sin_cos();
        [-x, -(y * cos - z * sin)]
    }

    #[test]
    fn a_structure_stands_and_turns_as_in_java() {
        for size in [[1, 1, 1], [3, 2, 5], [7, 4, 7]] {
            for point in [[0.0, 0.0, 0.0], [1.0, 2.0, 3.0], [2.5, 0.5, -1.0]] {
                for time in [0.0, 30.0, 200.5] {
                    let (java, ours) = (java(size, point, time), ours(size, point, time));
                    assert!((0..2).all(|side| (java[side] - ours[side]).abs() < 1e-4), "{size:?} {point:?} {time}: {java:?} {ours:?}");
                }
            }
        }
    }

    /// As in a picture of the real game: the top as it is, one side much darker and the other side changing as it turns.
    #[test]
    fn a_structure_is_lit_as_in_java() {
        let shade = |yaw: f32, normal: [f32; 3]| engine::lit(lamps(yaw, 30.0, LAMPS), normal);
        for (yaw, east) in [(10.0, 0.943), (45.0, 0.651), (60.0, 0.502), (90.0, 0.4)] {
            assert_eq!(shade(yaw, [0.0, 1.0, 0.0]), 1.0);
            assert!((shade(yaw, [0.0, 0.0, -1.0]) - 0.4).abs() < 1e-3);
            assert!((shade(yaw, [1.0, 0.0, 0.0]) - east).abs() < 1e-3, "{yaw}: {}", shade(yaw, [1.0, 0.0, 0.0]));
        }
    }
}
