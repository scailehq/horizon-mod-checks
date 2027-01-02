//! Shows in the world where the blocks of a structure go: `PreviewController` and what belongs to it.
use super::canvas::{Canvas, Pictures, WHITE};
use super::room::{Clock, word};
use super::stage::entity_of;
use crate::engine::{self, Ghost, Look};
use crate::game::Game;
use crate::i18n;
use crate::multiblock::{Multiblock, Place, Rotation, Spot};
use mod_api::{BlockState, ClientHost, CrosshairTarget, DrawContext, Host, HostBlockStates, ItemStack, SoundPlay, Text};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Further away than this from where it stands, nothing is shown.
const FAR: f64 = 64.0;
/// How long the word that it is done stays, and how long it takes to go away.
const WAIT: i32 = 40;
const TAIL: i32 = 10;
const SOUND_AT: i32 = 14;
const BAR: [i32; 2] = [180, 9];
const TITLE_Y: i32 = 12;

/// `PreviewProgress`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Progress {
    blocks: usize,
    done: usize,
    /// Places that have to be empty, and aren't.
    filled: usize,
    layer: usize,
    layers: usize,
}

impl Progress {
    fn is_complete(self, by_layer: bool) -> bool {
        self.blocks == self.done && self.filled == 0 && (!by_layer || self.layer >= self.layers)
    }

    /// `computeProgress`, of every block and whether it is there.
    fn of(all: &[(Spot, bool)], top: Option<i32>, by_layer: bool) -> Progress {
        let mut progress = Progress::default();
        for (spot, fits) in all.iter().filter(|(spot, _)| spot.matcher.matters() && top.is_none_or(|top| spot.at[1] <= top)) {
            let counts = spot.matcher.counts();
            progress.blocks += usize::from(counts);
            progress.done += usize::from(counts && *fits);
            progress.filled += usize::from(!counts && !fits);
        }
        if by_layer {
            let mut layers: Vec<i32> = all.iter().filter(|(spot, _)| spot.matcher.matters()).map(|(spot, _)| spot.at[1]).collect();
            layers.sort_unstable();
            layers.dedup();
            progress.layers = layers.len();
            progress.layer = match top {
                Some(top) => layers.iter().position(|layer| *layer == top).map_or(0, |at| at + 1),
                None => layers.len(),
            };
        }
        progress
    }
}

/// `getVisibleMaxY`: the lowest layer that isn't done, or the highest one.
fn top_layer(all: &[(Spot, bool)]) -> Option<i32> {
    let mut layers: BTreeMap<i32, bool> = BTreeMap::new();
    for (spot, fits) in all.iter().filter(|(spot, _)| spot.matcher.matters()) {
        *layers.entry(spot.at[1]).or_insert(true) &= fits;
    }
    layers.iter().find(|(_, whole)| !**whole).or_else(|| layers.iter().next_back()).map(|(layer, _)| *layer)
}

/// `rotationFromFacing`.
fn rotation(direction: &str) -> Rotation {
    match direction {
        "east" => Rotation::Clockwise,
        "south" => Rotation::Half,
        "west" => Rotation::Counterclockwise,
        _ => Rotation::None,
    }
}

/// `PreviewSession`.
struct Session {
    what: Arc<Multiblock>,
    name: Text,
    by_layer: bool,
    anchor: Option<Place>,
    anchored: bool,
    rotation: Rotation,
    /// How many ticks ago it was finished.
    complete: i32,
}

/// `PreviewSnapshot`: what the last picture of the world showed.
struct Seen {
    progress: Progress,
    looked_at: Option<BlockState>,
}

#[derive(Default)]
pub struct Preview {
    on: Option<Session>,
    seen: Option<Seen>,
    pictures: Pictures,
    /// This click only put the structure somewhere.
    clicked: bool,
}

/// What the player looks at: `Minecraft.hitResult`, as the block and the side of it.
enum Target {
    Block(Place, Place),
    Entity,
}

fn target(host: &dyn ClientHost) -> Option<Target> {
    match host.crosshair_target() {
        Some(CrosshairTarget::Block { pos, hit, .. }) => return Some(Target::Block([pos.x, pos.y, pos.z], hit.face)),
        Some(_) => return Some(Target::Entity),
        None => {}
    }
    // Java always has a place, also when there is nothing: as far away as the player can reach.
    let player = host.local_player()?;
    let (eyes, way) = (player.entity().eye_position(host)?, player.entity().view_vector(host)?);
    let reach = |id: &str, usual: f64| host.living(player.entity()).and_then(|living| living.attribute_value(host, id)).unwrap_or(usual);
    let far = reach("minecraft:block_interaction_range", 4.5).max(reach("minecraft:entity_interaction_range", 3.0));
    let at = std::array::from_fn(|axis| (eyes[axis] + way[axis] * far).floor() as i32);
    // `Direction.getApproximateNearest`.
    let axis = (0..3).fold(0, |best, axis| if way[axis].abs() > way[best].abs() { axis } else { best });
    let side = std::array::from_fn(|other| if other == axis { way[axis].signum() as i32 } else { 0 });
    Some(Target::Block(at, side))
}

fn beside(at: Place, side: Place) -> Place {
    std::array::from_fn(|axis| at[axis] + side[axis])
}

/// `Direction.fromYRot`.
pub fn direction(yaw: f32) -> &'static str {
    ["south", "west", "north", "east"][((f64::from(yaw) / 90.0 + 0.5).floor() as i64 & 3) as usize]
}

/// Where the player of this game looks. `EntityRef::direction` only answers on the server.
pub fn faces(host: &dyn ClientHost) -> Option<&'static str> {
    host.local_rotation().map(|[yaw, _]| direction(yaw))
}

fn facing(host: &dyn ClientHost) -> Rotation {
    faces(host).map_or(Rotation::None, rotation)
}

impl Preview {
    /// `setMultiblock`: the same one again puts it away.
    pub fn set(&mut self, what: Arc<Multiblock>, name: Text, by_layer: bool) {
        let same = self.on.as_ref().is_some_and(|on| Arc::ptr_eq(&on.what, &what));
        self.clear();
        if !same {
            let rotation = Rotation::None;
            self.on = Some(Session { what, name, by_layer, anchor: None, anchored: false, rotation, complete: 0 });
        }
    }

    /// `getCurrentPreviewMultiblock`.
    pub fn told(&self) -> Option<crate::api::Preview> {
        let on = self.on.as_ref()?;
        Some(crate::api::Preview {
            multiblock: on.what.clone(),
            anchor: on.anchor,
            facing: on.rotation,
            is_anchored: on.anchored,
            layer_by_layer: on.by_layer,
        })
    }

    pub fn clear(&mut self) {
        (self.on, self.seen) = (None, None);
    }

    /// `onPlayerInteract`: true when the click puts the structure there.
    pub fn click(&mut self, at: Place, direction: Option<&str>) -> bool {
        let Some(on) = self.on.as_mut().filter(|on| !on.anchored) else { return false };
        (on.anchor, on.anchored) = (Some(at), true);
        on.rotation = direction.map_or(Rotation::None, rotation);
        self.clicked = true;
        true
    }

    /// Whether this click was already used for that.
    pub fn has_clicked(&self) -> bool {
        self.clicked
    }

    /// Twenty times a second.
    pub fn tick(&mut self, host: &dyn ClientHost) {
        self.clicked = false;
        if host.client_session().client_level().is_none() {
            return self.clear();
        }
        let Some(on) = &mut self.on else { return };
        // Nothing seen, because it is too far away, counts as done in the original.
        let progress = self.seen.as_ref().map(|seen| seen.progress).unwrap_or_default();
        if !on.anchored || !progress.is_complete(on.by_layer) {
            on.complete = 0;
            return;
        }
        on.complete += 1;
        if on.complete == SOUND_AT {
            let sound = SoundPlay::ui("minecraft:entity.experience_orb.pickup").with_volume(0.25);
            host.play_local_sound(&sound, 0);
        }
    }

    /// `resolveForFrame`: where it stands now.
    fn place(on: &mut Session, host: &dyn ClientHost, target: Option<&Target>) -> Option<Place> {
        let player = host.local_player()?;
        if !on.anchored {
            on.rotation = facing(host);
            if let Some(Target::Block(at, _)) = target {
                on.anchor = Some(*at);
            }
            return on.anchor;
        }
        let at = on.anchor?;
        let middle = at.map(|at| f64::from(at) + 0.5);
        (player.entity().distance_to_sqr(host, middle)? <= FAR * FAR).then_some(at)
    }

    /// Before a picture of the world: what of the structure is there, and what has to show through.
    pub fn look(&mut self, host: &dyn ClientHost, clock: Clock) {
        self.seen = None;
        let Some(on) = &mut self.on else { return };
        let Some(level) = host.client_session().client_level() else { return };
        let target = target(host);
        let Some(anchor) = Self::place(on, host, target.as_ref()) else { return };
        let game = Game(host);
        let Some(air) = host.block_state_id("minecraft:air") else { return };
        let world = |at: Place| level.block_state(host, at).unwrap_or(air);
        let mut all: Vec<(Spot, bool)> = (on.what.stand(anchor, on.rotation, true, false).into_iter())
            .map(|spot| {
                let fits = !spot.matcher.matters() || spot.fits(on.rotation, &world, &game).unwrap_or(false);
                (spot, fits)
            })
            .collect();
        let top = if on.by_layer && on.anchored { top_layer(&all) } else { None };
        let mut progress = Progress::of(&all, top, on.by_layer);
        if !on.anchored {
            (progress.blocks, progress.done) = (0, 0);
        }
        all.retain(|(spot, _)| top.is_none_or(|top| spot.at[1] <= top));
        let looked_at = match target {
            Some(Target::Block(at, side)) => Some(beside(at, side)),
            _ => None,
        };
        let shown = |spot: &Spot| spot.matcher.shown(clock.ticks, &game);
        let state = looked_at.and_then(|at| all.iter().find(|(spot, _)| spot.at == at)).and_then(|(spot, _)| shown(spot));
        self.seen = Some(Seen { progress, looked_at: state });

        let turned = |spot: &Spot| shown(spot).map(|state| crate::multiblock::Blocks::rotated(&game, state, on.rotation));
        let inside = |spot: &Spot| std::array::from_fn(|axis| spot.at[axis] - anchor[axis]);
        let mut ghosts = Vec::new();
        for (spot, _) in all.iter().filter(|(spot, fits)| spot.matcher.matters() && !fits) {
            let Some(mut state) = turned(spot) else { continue };
            if was_an_entity(host, state) {
                continue;
            }
            let alpha = if looked_at == Some(spot.at) { 0.6 + ((clock.total() * 0.3).sin() + 1.0) * 0.1 } else { 0.3 };
            let mut size = 1.0001;
            if state.block() == air.block() {
                // Something has to go away here.
                let Some(red) = host.block_state_id("minecraft:red_concrete") else { continue };
                (state, size) = (red, 0.3);
            }
            let look = Look::Model { size, late: false };
            ghosts.push(Ghost { at: spot.at, inside: inside(spot), state, alpha: (alpha * 255.0) as u8, look });
        }
        // In the original these also show over the ones that are there already.
        for (spot, _) in &all {
            let Some(state) = turned(spot) else { continue };
            let look = match entity_of(host, state) {
                _ if was_an_entity(host, state) => Look::Model { size: 1.0, late: true },
                Some(kind) => Look::Entity { kind: kind.to_string() },
                None => continue,
            };
            ghosts.push(Ghost { at: spot.at, inside: inside(spot), state, alpha: (0.6 * 255.0) as u8, look });
        }
        engine::show(ghosts);
    }

    /// `PreviewHudRenderer`: the name, a bar and what is missing, on top of the window.
    pub fn draw(&mut self, host: &dyn ClientHost, draw: &mut dyn DrawContext, clock: Clock) {
        let Some(on) = &self.on else { return };
        let time = if on.complete == 0 { 0.0 } else { on.complete as f32 + clock.partial };
        if time > (WAIT + TAIL) as f32 {
            return self.clear();
        }
        let progress = self.seen.as_ref().map(|seen| seen.progress).unwrap_or_default();
        let looked_at = self.seen.as_ref().and_then(|seen| seen.looked_at);
        let mut canvas = Canvas::new(host, draw, &self.pictures);
        canvas.shift(0.0, -(time - WAIT as f32).max(0.0) * 4.0);
        let x = canvas.screen()[0] / 2;
        let half = canvas.width(&on.name) as f32 / 2.0;
        canvas.text_at(&on.name, x as f32 - half, TITLE_Y as f32, WHITE, false);
        let [wide, high] = BAR;
        let (left, top) = (x - wide / 2, TITLE_Y + 10);
        let middle = |canvas: &Canvas<'_>, text: &Text| (x as f32 - canvas.width(text) as f32 / 2.0) as i32;
        if on.complete > 0 {
            let text = word(i18n::COMPLETE);
            let at = middle(&canvas, &text);
            canvas.push();
            canvas.shift(0.0, time.min((high + 5) as f32));
            canvas.text(&text, at, top + high - 10, 0xFF00_FF00, false);
            canvas.pop();
        }
        canvas.fill(left - 1, top - 1, left + wide + 1, top + high + 1, 0xFF00_0000);
        canvas.fill(left, top, left + wide, top + high, 0xFF66_6666);
        let share = progress.done as f32 / progress.blocks.max(1) as f32;
        let (bright, dark) = colors(share);
        canvas.fill_down(left, top, left + (wide as f32 * share) as i32, top + high, bright, dark);
        if on.anchored {
            if let Some(stack) = looked_at.and_then(|state| item_of(host, state)) {
                if let Ok(name) = host.hover_name_text(&stack) {
                    canvas.text(&name, left + 20, top + high + 8, WHITE, false);
                }
                canvas.item(&stack, left, top + high + 2);
            }
            if on.complete == 0 {
                count(&mut canvas, progress, left, top + high + 2);
            }
            if on.by_layer && progress.layers > 0 {
                let numbers = [progress.layer, progress.layers].map(|number| Text::literal(number.to_string()));
                let text = Text::translate(i18n::LAYER_BY_LAYER.to_owned(), numbers.into());
                let at = middle(&canvas, &text);
                canvas.text(&text, at, top + high + 18, WHITE, false);
            }
        } else {
            let text = word(i18n::NOT_ANCHORED);
            let at = middle(&canvas, &text);
            canvas.text(&text, at, top + high + 8, WHITE, false);
        }
        canvas.done();
    }
}

/// `drawBuildCount`.
fn count(canvas: &mut Canvas<'_>, progress: Progress, left: i32, y: i32) {
    if progress.done == progress.blocks && progress.filled > 0 {
        let text = word(i18n::REMOVE_BLOCKS);
        let at = ((left + BAR[0] / 2) as f32 - canvas.width(&text) as f32 / 2.0) as i32;
        return canvas.text(&text, at, y + 2, 0xFFDA_4E3F, true);
    }
    let text = Text::literal(format!("{}/{}", progress.done, progress.blocks));
    let at = left + BAR[0] - canvas.width(&text);
    canvas.text(&text, at, y, WHITE, true);
}

/// `getCloneItemStack`, of a block that stands alone.
fn item_of(host: &dyn Host, state: BlockState) -> Option<ItemStack> {
    let id = state.block().id(host);
    let states = host.block_states();
    let property = |name| state.property(&states, name).ok().flatten().map(str::to_owned);
    let sticky = property("type").is_some_and(|kind| kind == "sticky");
    let item = match picked(&id, sticky) {
        Some(item) => item.to_owned(),
        None => engine::picked(host, state)?,
    };
    // How bright a light is, and how full of honey a hive.
    let kept = match &*id {
        "minecraft:light" => Some("level"),
        "minecraft:beehive" | "minecraft:bee_nest" => Some("honey_level"),
        _ => None,
    };
    let more = kept.and_then(|name| Some(format!(",components:{{\"minecraft:block_state\":{{{name}:\"{}\"}}}}", property(name)?)));
    host.item_from_snbt(&format!("{{id:\"{item}\",count:1{}}}", more.unwrap_or_default()))
}

/// The blocks of the game that give another item than their own. The game has this list too, where no mod can ask.
fn picked(block: &str, sticky: bool) -> Option<&'static str> {
    Some(match block.strip_prefix("minecraft:")? {
        "piston_head" if sticky => "minecraft:sticky_piston",
        "piston_head" => "minecraft:piston",
        "pumpkin_stem" | "attached_pumpkin_stem" => "minecraft:pumpkin_seeds",
        "melon_stem" | "attached_melon_stem" => "minecraft:melon_seeds",
        "wheat" => "minecraft:wheat_seeds",
        "carrots" => "minecraft:carrot",
        "potatoes" => "minecraft:potato",
        "beetroots" => "minecraft:beetroot_seeds",
        "torchflower_crop" => "minecraft:torchflower_seeds",
        "bamboo_sapling" => "minecraft:bamboo",
        "sweet_berry_bush" => "minecraft:sweet_berries",
        "cave_vines" | "cave_vines_plant" => "minecraft:glow_berries",
        "big_dripleaf_stem" => "minecraft:big_dripleaf",
        "kelp_plant" => "minecraft:kelp",
        "tall_seagrass" => "minecraft:seagrass",
        "twisting_vines_plant" => "minecraft:twisting_vines",
        "weeping_vines_plant" => "minecraft:weeping_vines",
        "candle_cake" => "minecraft:cake",
        name if name.ends_with("_candle_cake") => "minecraft:cake",
        _ => return None,
    })
}

/// The color of the bar at its top and its bottom, from red to green: `Mth.hsvToRgb`, and `Color.darker` of it.
fn colors(share: f32) -> (u32, u32) {
    let hue = share / 3.0;
    let step = (hue * 6.0) as i32 % 6;
    let part = hue * 6.0 - step as f32;
    let [red, green] = match step {
        0 => [1.0, part],
        1 => [1.0 - part, 1.0],
        _ => [0.0, 1.0],
    }
    .map(|part: f32| (part * 255.0) as u32);
    let darker = |part: u32| (f64::from(part) * 0.7) as u32;
    (0xFF00_0000 | red << 16 | green << 8, 0xFF00_0000 | darker(red) << 16 | darker(green) << 8)
}

/// Beds and signs have a model like any other block since Minecraft 26.4. In the original's game they were still drawn as
/// chests are, and chests show through less.
fn was_an_entity(host: &dyn Host, state: BlockState) -> bool {
    let id = state.block().id(host);
    id.starts_with("minecraft:") && ["_bed", "_sign"].iter().any(|end| id.ends_with(end))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::multiblock::{Kind, Matcher};

    fn spot(y: i32, counts: bool) -> Spot {
        let kind = Kind::Predicate { id: "modonomicon:air".to_owned(), counts };
        Spot { at: [0, y, 0], matcher: Arc::new(Matcher { display: None, kind }) }
    }

    #[test]
    fn the_player_faces_a_side_as_in_java() {
        let sides = [0.0, 44.9, 45.0, 90.0, 180.0, -180.0, -90.0, -45.1, -45.0, 359.0, 765.0].map(direction);
        let java = ["south", "south", "west", "west", "north", "north", "east", "east", "south", "south", "west"];
        assert_eq!(sides, java);
    }

    #[test]
    fn layers_come_one_after_the_other() {
        let mut all = vec![(spot(0, true), true), (spot(1, true), false), (spot(1, true), true), (spot(2, true), false)];
        assert_eq!(top_layer(&all), Some(1));
        let progress = Progress::of(&all, Some(1), true);
        assert_eq!(progress, Progress { blocks: 3, done: 2, filled: 0, layer: 2, layers: 3 });
        assert!(!progress.is_complete(true));
        all.iter_mut().for_each(|(_, fits)| *fits = true);
        assert_eq!(top_layer(&all), Some(2));
        assert!(Progress::of(&all, Some(2), true).is_complete(true));
    }

    #[test]
    fn something_in_the_way_is_counted_apart() {
        let progress = Progress::of(&[(spot(0, false), false), (spot(0, true), true)], None, false);
        assert_eq!(progress, Progress { blocks: 1, done: 1, filled: 1, layer: 0, layers: 0 });
        assert!(!progress.is_complete(false));
        // Too far away to see anything.
        assert!(Progress::default().is_complete(true));
    }

    #[test]
    fn the_bar_goes_from_red_to_green() {
        assert_eq!(colors(0.0), (0xFFFF_0000, 0xFFB2_0000));
        assert_eq!(colors(0.5), (0xFFFF_FF00, 0xFFB2_B200));
        assert_eq!(colors(1.0), (0xFF00_FF00, 0xFF00_B200));
    }
}
