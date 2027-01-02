//! What this mod needs of the game itself, where Horizon's mod API has no question for it. `src/mixins` answers.
use crate::multiblock::Place;
use crate::client::toast::Toast;
use mod_api::{BlockState, Host, HostBlockStates, Text};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};

thread_local! {
    /// Only true while [`is_solid`] asks.
    static SOLID: Cell<bool> = const { Cell::new(false) };
    /// Only there while [`picked`] asks: the answer.
    static PICKED: RefCell<Option<String>> = const { RefCell::new(None) };
    /// What stands in the world without being there, for the picture that is made now.
    static GHOSTS: RefCell<Vec<Ghost>> = const { RefCell::new(Vec::new()) };
    /// Only there while a structure is drawn on a page: its lamps, and whether something beside a model comes now.
    static LAMPS: Cell<Option<Lamps>> = const { Cell::new(None) };
    static PARTIAL: Cell<f32> = const { Cell::new(0.0) };
    static BESIDE: Cell<bool> = const { Cell::new(false) };
    /// The colors that plants and such have where the structure stands, and how bright its faces so far were.
    static COLORS: RefCell<HashMap<[i32; 3], u32>> = RefCell::default();
    static SHADES: RefCell<Vec<(f32, f32)>> = const { RefCell::new(Vec::new()) };
    /// Where a structure on a page is looked at from, and the side that the face that comes now belongs to.
    static TOWARD: Cell<[f32; 3]> = const { Cell::new([0.0; 3]) };
    static SIDE: Cell<[i32; 3]> = const { Cell::new([0; 3]) };
    static ASKS_BESIDE: Cell<bool> = const { Cell::new(false) };
    /// The faces that need more care, and which structure they are of.
    static FACES: RefCell<(u64, HashMap<Corners, Face>)> = RefCell::default();
    /// Only there while an animal is drawn on a page.
    static ANIMAL: Cell<Option<Pose>> = const { Cell::new(None) };
    static SIZE: Cell<[f32; 2]> = const { Cell::new([1.0; 2]) };
    /// Where the mouse is while the game asks what an item says.
    static MOUSE: Cell<i32> = const { Cell::new(0) };
}

pub fn set_mouse(x: f32) {
    MOUSE.set(x as i32);
}

pub fn mouse() -> i32 {
    MOUSE.get()
}

type Lamps = [[f32; 3]; 2];
/// The exact corners of a face.
type Corners = [[u32; 3]; 4];

#[derive(Clone, Copy, Default)]
pub struct Face {
    /// It has no shade of its side, as the leaves of plants.
    pub bright: bool,
    /// The world gives it a color. The game shows sugar cane without one here.
    pub tinted: bool,
}

fn exact(corners: [[f32; 3]; 4]) -> Corners {
    corners.map(|corner| corner.map(f32::to_bits))
}

/// Lights a structure until this is dropped.
pub(crate) struct Lit(());

impl Lit {
    /// `partial` is how far the game is into its tick.
    pub fn new(lamps: Lamps, colors: HashMap<[i32; 3], u32>, partial: f32) -> Lit {
        PARTIAL.set(partial);
        LAMPS.set(Some(lamps));
        COLORS.set(colors);
        SHADES.take();
        Lit(())
    }
}

/// For the mixin: how far the game is into its tick, while a structure is drawn on a page.
pub fn page_time() -> Option<f32> {
    LAMPS.get().map(|_| PARTIAL.get())
}

impl Drop for Lit {
    fn drop(&mut self) {
        LAMPS.set(None);
        COLORS.take();
    }
}

/// A face says how bright it is by how solid it is: the game gives a face its color before it says where that is.
const MARKS: std::ops::Range<u32> = 240..255;

fn shaded(rgb: u32, shade: f32) -> u32 {
    let part = |shift: u32| (((rgb >> shift & 255) as f32 * shade) as u32).min(255);
    0xFF00_0000 | part(0) << 16 | part(8) << 8 | part(16)
}

/// For the mixin: the color (ABGR) of a face of a model that is this bright.
pub fn mark(color: u32, shade: f32) -> Option<u32> {
    if BESIDE.get() || color != u32::MAX {
        return None;
    }
    let shade = (shade, shade / lit(LAMPS.get()?, SIDE.get().map(|part| part as f32)));
    let at = SHADES.with_borrow_mut(|shades| {
        shades.iter().position(|known| *known == shade).unwrap_or_else(|| {
            shades.push(shade);
            shades.len() - 1
        })
    });
    let mark = u32::try_from(at).ok().and_then(|at| MARKS.clone().nth(at as usize))?;
    Some(mark << 24 | shaded(0xFF_FFFF, shade.0) & 0xFF_FFFF)
}

/// For the mixin `waving`: whether it has to tell the faces of this structure.
pub fn looks_at(toward: [f32; 3], structure: u64) -> bool {
    TOWARD.set(toward);
    FACES.with_borrow(|faces| faces.0 != structure)
}

pub fn tell_faces(structure: u64, faces: impl Iterator<Item = ([[f32; 3]; 4], Face)>) {
    FACES.set((structure, faces.map(|(corners, face)| (exact(corners), face)).collect()));
}

/// For the mixin: the game asks for the block next to a face, and not for its light.
pub fn asks_beside() {
    ASKS_BESIDE.set(LAMPS.get().is_some());
}

/// For the mixin `model`: what the game takes for the direction of a face on this side. It leaves out what faces away by
/// this, but the leaves of a plant stand aslant between two sides. So it hears that all face the player, and
/// [`faces_away`] leaves them out.
pub fn side(side: [i32; 3]) -> Option<[i32; 3]> {
    LAMPS.get()?;
    BESIDE.set(false);
    if ASKS_BESIDE.replace(false) {
        return None;
    }
    SIDE.set(side);
    Some(TOWARD.get().map(|part| (part * 1000.0).round() as i32))
}

fn out_of([a, b, c, _]: [[f32; 3]; 4]) -> [f32; 3] {
    let [e, f]: [[f32; 3]; 2] = [b, c].map(|to| std::array::from_fn(|axis| to[axis] - a[axis]));
    std::array::from_fn(|axis| {
        let (next, last) = ((axis + 1) % 3, (axis + 2) % 3);
        e[next] * f[last] - e[last] * f[next]
    })
}

/// For the mixin: whether only the back of this face of a model is seen.
pub fn faces_away(corners: [[f32; 3]; 4], color: u32) -> bool {
    let toward = TOWARD.get();
    LAMPS.get().is_some() && MARKS.contains(&(color >> 24)) && (0..3).map(|axis| out_of(corners)[axis] * toward[axis]).sum::<f32>() <= 0.0
}

/// For the mixin: the color of a marked face with these corners. A gray one has no color of its own.
pub fn colored(corners: [[f32; 3]; 4], color: u32) -> Option<u32> {
    let mark = color >> 24;
    let lamps = LAMPS.get()?;
    if !MARKS.contains(&mark) {
        return None;
    }
    let known = SHADES.with_borrow(|shades| shades.get((mark - MARKS.start) as usize).copied())?;
    let Face { bright, tinted } = FACES.with_borrow(|faces| faces.1.get(&exact(corners)).copied()).unwrap_or_default();
    let out = out_of(corners);
    let long = out.iter().map(|side| side * side).sum::<f32>().sqrt().max(f32::EPSILON);
    // NeoForge lights a face by where it really looks. The game takes the nearest of the six sides, also for the shade.
    let shade = lit(lamps, out.map(|side| side / long)) * if bright { 1.0 } else { known.1 };
    let [red, green, blue] = [color & 255, color >> 8 & 255, color >> 16 & 255];
    if red == green && green == blue && !tinted {
        return Some(shaded(0xFF_FFFF, shade));
    }
    let brighter = |shift: u32| (((color >> shift & 255) as f32 / known.0 * shade) as u32).min(255) << shift;
    let plain = 0xFF00_0000 | brighter(0) | brighter(8) | brighter(16);
    let middle: [f32; 3] = std::array::from_fn(|axis| corners.iter().map(|corner| corner[axis]).sum::<f32>() / 4.0);
    // Just behind the face, where its own block is.
    let own = [-0.01, 0.01].into_iter().find_map(|step| {
        let place = std::array::from_fn(|axis| (middle[axis] + out[axis] / long * step).floor() as i32);
        COLORS.with_borrow(|colors| colors.get(&place).copied())
    });
    Some(own.map_or(plain, |own| shaded(own, shade)))
}

/// `minecraft_mix_light` of the game's shaders.
pub(crate) fn lit(lamps: Lamps, normal: [f32; 3]) -> f32 {
    let light = lamps.map(|lamp| (0..3).map(|axis| lamp[axis] * normal[axis]).sum::<f32>().max(0.0));
    ((light[0] + light[1]) * 0.6 + 0.4).min(1.0)
}

/// For the mixin: what comes now isn't a block's model, but what the game draws beside it.
pub fn draws_beside() {
    BESIDE.set(true);
}

/// For the mixin: how bright a face of a structure on a page is, when one is drawn. A model's faces have the shade of
/// blocks in the world too.
pub fn face_shade(normal: [f32; 3], in_the_world: impl Fn([f32; 3]) -> f32) -> Option<f32> {
    let lamps = LAMPS.get()?;
    if BESIDE.get() {
        return Some(lit(lamps, normal));
    }
    let side = SIDE.get().map(|part| part as f32);
    Some(lit(lamps, side) * in_the_world(side))
}

/// How an animal stands, in degrees.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pose {
    pub body: f32,
    pub head: f32,
    pub pitch: f32,
}

pub(crate) fn set_animal(pose: Option<Pose>) {
    ANIMAL.set(pose);
}

/// For the mixin: how wide and how high the animal is that is drawn now.
pub fn tell_size(size: [f32; 2]) {
    SIZE.set(size);
}

pub(crate) fn animal_size() -> [f32; 2] {
    SIZE.get()
}

/// For the mixin.
pub fn animal() -> Option<Pose> {
    ANIMAL.get()
}

/// `BlockStateBase.isSolid`, exactly as the game knows it.
pub fn is_solid(host: &dyn Host, state: BlockState) -> bool {
    SOLID.set(true);
    // The mixin `solid` answers in place of this question, and only while something is asked.
    let solid = host.block_states().has_block_entity(state);
    SOLID.set(false);
    solid == Some(true)
}

/// For the mixin.
pub fn asks_solid() -> bool {
    SOLID.get()
}

/// The item that the game gives who picks this block, as its table says it: a plant in a pot is that plant. What the
/// game only decides later, such as the seeds of a stem, `preview::picked` knows.
pub fn picked(host: &dyn Host, state: BlockState) -> Option<String> {
    PICKED.set(Some(String::new()));
    host.block_states().has_block_entity(state);
    PICKED.take().filter(|item| !item.is_empty())
}

/// For the mixin `solid`, which answers this question too.
pub fn asks_picked() -> bool {
    PICKED.with_borrow(Option::is_some)
}

pub fn tell_picked(item: &str) {
    PICKED.set(Some(item.to_owned()));
}

#[derive(Clone, Debug, PartialEq)]
pub enum Look {
    /// The block's model, this big, around its middle. `late` with the chests and the like, instead of with the blocks.
    Model { size: f32, late: bool },
    /// What the game draws beside the model, such as a chest: the kind of block entity.
    Entity { kind: String },
}

/// A block that is seen through.
#[derive(Clone, Debug, PartialEq)]
pub struct Ghost {
    pub at: Place,
    /// Its place inside the structure: a banner waves by that.
    pub inside: Place,
    pub state: BlockState,
    /// Of 255.
    pub alpha: u8,
    pub look: Look,
}

pub fn show(ghosts: Vec<Ghost>) {
    GHOSTS.set(ghosts);
}

/// For the mixin: what there is to draw, once.
pub fn ghosts() -> Vec<Ghost> {
    GHOSTS.take()
}

/// `CardinalLighting`: how bright a side is, of 255. In the order down, up, north, south, west, east; none for a face
/// that is the same on all sides, such as a flower's.
pub fn shade(side: Option<u8>, nether: bool) -> u32 {
    match side {
        Some(0 | 1) | None if nether => 229,
        Some(0) => 127,
        Some(2 | 3) => 204,
        Some(4 | 5) => 153,
        _ => 255,
    }
}

/// `MeshData.sortQuads`: the faces that are the furthest away come first.
pub fn far_first<V>(faces: &mut [[V; 4]], at: impl Fn(&V) -> [f32; 3]) {
    faces.sort_by_cached_key(|face| {
        let (one, other) = (at(&face[0]), at(&face[2]));
        let far: f32 = (0..3).map(|axis| ((one[axis] + other[axis]) / 2.0).powi(2)).sum();
        std::cmp::Reverse(far.to_bits())
    });
}

/// The messages in the corner that the game holds for us, by their number, and what they show.
static TOASTS: Mutex<Vec<(i64, Arc<Toast>)>> = Mutex::new(Vec::new());
/// Those that the game doesn't have yet.
static NEW: Mutex<Vec<(i64, Text)>> = Mutex::new(Vec::new());
static LAST: AtomicI64 = AtomicI64::new(0);
static RELOAD: AtomicBool = AtomicBool::new(false);
/// Our own messages are drawn as if they were a layer over the game with this name.
pub const TOAST: &str = "modonomicon:toast";

thread_local! {
    static DRAWN: Cell<(i64, [f32; 2])> = const { Cell::new((0, [0.0; 2])) };
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A message that looks as one about an advancement.
pub(crate) fn toast(title: Text, toast: Toast) {
    let number = LAST.fetch_add(1, Ordering::Relaxed) + 1;
    lock(&TOASTS).push((number, Arc::new(toast)));
    lock(&NEW).push((number, title));
}

/// For the mixin: the new ones. `is_there` tells which ones the game still has.
pub fn new_toasts(is_there: impl Fn(i64) -> bool) -> Vec<(i64, Text)> {
    let mut all = lock(&TOASTS);
    if all.is_empty() {
        return Vec::new();
    }
    let new = std::mem::take(&mut *lock(&NEW));
    all.retain(|(number, _)| is_there(*number) || new.iter().any(|new| new.0 == *number));
    new
}

/// For the mixin: which one is drawn now, and where.
pub fn draws_toast(number: i64, at: [f32; 2]) {
    DRAWN.set((number, at));
}

pub(crate) fn drawn_toast() -> Option<(Arc<Toast>, [f32; 2])> {
    let (number, at) = DRAWN.get();
    let all = lock(&TOASTS);
    all.iter().find(|toast| toast.0 == number).map(|toast| (toast.1.clone(), at))
}

/// `Minecraft.reloadResourcePacks`, at the next picture.
pub(crate) fn reload_packs() {
    RELOAD.store(true, Ordering::Relaxed);
}

/// For the mixin.
pub fn wants_reload() -> bool {
    RELOAD.swap(false, Ordering::Relaxed)
}

/// How the item of each book looks: the file in `assets/<mod>/items` that the book names.
static LOOKS: RwLock<BTreeMap<String, String>> = RwLock::new(BTreeMap::new());

pub(crate) fn set_looks(looks: BTreeMap<String, String>) {
    *LOOKS.write().unwrap_or_else(PoisonError::into_inner) = looks;
}

/// `BookModel`: none for the usual look, also when a book names that one.
pub fn look_of(book: &str) -> Option<String> {
    LOOKS.read().unwrap_or_else(PoisonError::into_inner).get(book).filter(|look| *look != crate::item::BOOK).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ghost_is_as_bright_as_in_java() {
        let sides = [0, 1, 2, 3, 4, 5];
        assert_eq!(sides.map(|side| shade(Some(side), false)), [127, 255, 204, 204, 153, 153]);
        assert_eq!(sides.map(|side| shade(Some(side), true)), [229, 229, 204, 204, 153, 153]);
        assert_eq!([false, true].map(|nether| shade(None, nether)), [255, 229]);
    }

    #[test]
    fn what_is_far_away_is_drawn_first() {
        let face = |z: f32| [[0.0, 0.0, z], [1.0, 0.0, z], [1.0, 1.0, z], [0.0, 1.0, z]];
        let mut faces = [2.0, -5.0, 0.5, 3.0].map(face);
        far_first(&mut faces, |at| *at);
        assert_eq!(faces.map(|face| face[0][2]), [-5.0, 3.0, 2.0, 0.5]);
    }

    /// The top of a block and a plant that stands across its place, both a green of the game's own at first.
    #[test]
    fn a_face_gets_the_color_of_its_place() {
        assert_eq!(mark(u32::MAX, 0.5), None);
        let lit = Lit::new([[0.0; 3]; 2], HashMap::from([([0, 0, 0], 0x80_4020), ([0, 1, 0], 0x10_2030)]), 0.5);
        assert_eq!(page_time(), Some(0.5));
        let bright = mark(u32::MAX, 1.0).unwrap();
        let dark = mark(u32::MAX, 0.5).unwrap();
        assert_ne!(bright >> 24, dark >> 24);
        let top = [[0.0, 1.0, 0.0], [0.0, 1.0, 1.0], [1.0, 1.0, 1.0], [1.0, 1.0, 0.0]];
        let across = [[0.1, 2.0, 0.1], [0.1, 1.0, 0.1], [0.9, 1.0, 0.9], [0.9, 2.0, 0.9]];
        let green = |mark: u32| mark & 0xFF00_0000 | 0x00_6BBD7C;
        assert_eq!(colored(top, green(bright)), Some(0xFF20_4080));
        assert_eq!(colored(across, green(dark)), Some(0xFF18_1008));
        assert_eq!(colored(top, dark), Some(0xFF7F_7F7F));
        assert_eq!(colored(top, 0xFF00_6BBD), None);
        drop(lit);
        assert_eq!(colored(top, green(bright)), None);
    }
}
