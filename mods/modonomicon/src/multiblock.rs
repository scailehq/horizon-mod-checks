//! Structures of blocks that a book shows and that somebody can build, `Multiblock` with its `StateMatcher`s.
use crate::ids::{self, own};
use crate::json::{self, Object, Result, Value, object};
use crate::order;
use mod_api::{BlockKey, BlockState, StructureRotation};
use std::collections::HashMap;
use std::sync::Arc;

pub type Place = [i32; 3];

/// What the game knows about blocks.
pub trait Blocks {
    /// `BlockStateParser.parseForBlock`.
    fn parse(&self, text: &str) -> Option<BlockState>;
    fn default_of(&self, block: BlockKey) -> BlockState;
    /// The blocks of a tag in its own order. None when there is no such tag.
    fn tag(&self, id: &str) -> Option<Vec<BlockKey>>;
    fn property(&self, state: BlockState, name: &str) -> Option<String>;
    fn is_air(&self, state: BlockState) -> bool;
    /// `BlockState.isSolid`.
    fn is_solid(&self, state: BlockState) -> bool;
    fn rotated(&self, state: BlockState, rotation: Rotation) -> BlockState;
}

/// `Rotation`, in its own order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rotation {
    #[default]
    None,
    Clockwise,
    Half,
    Counterclockwise,
}

impl Rotation {
    pub const ALL: [Rotation; 4] = [Rotation::None, Rotation::Clockwise, Rotation::Half, Rotation::Counterclockwise];

    /// `fixHorizontal`: the way back.
    pub fn back(self) -> Rotation {
        match self {
            Rotation::Clockwise => Rotation::Counterclockwise,
            Rotation::Counterclockwise => Rotation::Clockwise,
            other => other,
        }
    }

    /// `BlockPos.rotate`.
    pub fn turn(self, [x, y, z]: Place) -> Place {
        match self {
            Rotation::None => [x, y, z],
            Rotation::Clockwise => [-z, y, x],
            Rotation::Half => [-x, y, -z],
            Rotation::Counterclockwise => [z, y, -x],
        }
    }

    pub fn of_game(self) -> StructureRotation {
        match self {
            Rotation::None => StructureRotation::None,
            Rotation::Clockwise => StructureRotation::Clockwise90,
            Rotation::Half => StructureRotation::Clockwise180,
            Rotation::Counterclockwise => StructureRotation::Counterclockwise90,
        }
    }
}

/// `StateMatcher`.
#[derive(Clone, Debug, PartialEq)]
pub struct Matcher {
    pub display: Option<BlockState>,
    pub kind: Kind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Any,
    Display,
    Block(BlockKey),
    State(BlockState),
    Properties { block: BlockKey, properties: Vec<(String, String)> },
    Predicate { id: String, counts: bool },
    /// What it can show if nothing else is given: every block of the tag.
    Tag { blocks: Vec<BlockKey>, properties: Vec<(String, String)>, bedrock: BlockState },
}

/// The part of a text that `BlockStateParser` reads: the name, and the properties behind it.
fn block_text(text: &str) -> (&str, &str) {
    let name = text.find(|sign| !matches!(sign, 'a'..='z' | '0'..='9' | '_' | '-' | '.' | '/' | ':')).unwrap_or(text.len());
    let (name, rest) = text.split_at(name);
    let end = if rest.starts_with('[') { rest.find(']').map_or(rest.len(), |end| end + 1) } else { 0 };
    (name, &rest[..end])
}

/// The properties between `[` and `]`.
fn properties(text: &str) -> Result<Vec<(String, String)>> {
    let Some(text) = text.strip_prefix('[') else { return Ok(Vec::new()) };
    let text = text.strip_suffix(']').ok_or("Expected closing ] for block state properties")?.trim();
    let clean = |part: &str| part.trim().trim_matches(['"', '\'']).to_owned();
    let parts = text.split(',').filter(|part| !part.trim().is_empty());
    parts
        .map(|part| {
            let (name, value) =
                part.split_once('=').ok_or_else(|| format!("Expected value for property '{}'", part.trim()))?;
            Ok((clean(name), clean(value)))
        })
        .collect()
}

impl Matcher {
    fn any() -> Matcher {
        Matcher { display: None, kind: Kind::Any }
    }

    fn air(blocks: &dyn Blocks) -> Matcher {
        Matcher { display: blocks.parse("minecraft:air"), kind: Kind::Predicate { id: own("air"), counts: false } }
    }

    fn read(json: &Object, blocks: &dyn Blocks) -> Result<Matcher> {
        let state = |text: &str| {
            let (name, rest) = block_text(text);
            blocks.parse(&format!("{name}{rest}")).ok_or_else(|| format!("Failed to parse block state '{text}'"))
        };
        let text = |name: &str| match json.get(name) {
            Some(Value::String(text)) => Ok(text.as_str()),
            Some(other) => Err(format!("Not a string: {other}")),
            None => Err(format!("No key {name}")),
        };
        let kind = json::id(json, "type")?;
        let display = json.contains_key("display").then(|| text("display").and_then(state)).transpose()?;
        let kind = match kind.strip_prefix("modonomicon:").unwrap_or(&kind) {
            "any" => return Ok(Matcher::any()),
            "display" => Kind::Display,
            "block" => {
                let id = ids::parse(text("block")?)?;
                Kind::Block(blocks.parse(&id).ok_or_else(|| format!("Unknown block {id}"))?.block())
            }
            "blockstate" => Kind::State(state(text("block")?)?),
            "blockstateproperty" => {
                let text = text("block")?;
                Kind::Properties { block: state(text)?.block(), properties: properties(block_text(text).1)? }
            }
            "predicate" => Kind::Predicate {
                id: json::id(json, "predicate")?,
                counts: match json.get("counts_towards_total_blocks") {
                    None => true,
                    Some(Value::Bool(yes)) => *yes,
                    Some(other) => return Err(format!("Not a boolean: {other}")),
                },
            },
            "tag" => {
                let text = text("tag")?;
                let (name, rest) = block_text(text.strip_prefix('#').unwrap_or(text));
                let found = ids::parse(name).and_then(|id| {
                    let tag = blocks.tag(&id).ok_or_else(|| format!("Unknown block tag '{id}'"))?;
                    Ok((tag, properties(rest)?))
                });
                let (tag, properties) = found.unwrap_or_else(|why| {
                    crate::log::error(&format!(
                        "Failed to parse Tag and BlockState properties from json member \"tag\" for TagMatcher: #{name}{rest}. Will use \"modonomicon:bedrock\" as fallback, Exception: {why}"
                    ));
                    Default::default()
                });
                let bedrock = state("minecraft:bedrock")?;
                Kind::Tag { blocks: tag, properties, bedrock }
            }
            _ => return Err(format!("Unknown state matcher type {kind}")),
        };
        Ok(Matcher { display, kind })
    }

    /// `getDisplayedState`. A `display` without a block to show shows nothing.
    pub fn shown(&self, ticks: i64, blocks: &dyn Blocks) -> Option<BlockState> {
        self.display.or_else(|| match &self.kind {
            Kind::Any | Kind::Display | Kind::Predicate { .. } => None,
            Kind::Block(block) | Kind::Properties { block, .. } => Some(blocks.default_of(*block)),
            Kind::State(state) => Some(*state),
            Kind::Tag { blocks: all, bedrock, .. } => match all.len() {
                0 => Some(*bedrock),
                count => Some(blocks.default_of(all[(ticks / 20) as usize % count])),
            },
        })
    }

    /// `getStatePredicate`. An error is what the original throws.
    pub fn fits(&self, state: BlockState, blocks: &dyn Blocks) -> Result<bool> {
        let have = |wanted: &[(String, String)]| {
            wanted.iter().all(|(name, value)| blocks.property(state, name).as_ref() == Some(value))
        };
        Ok(match &self.kind {
            Kind::Any | Kind::Display => true,
            Kind::Block(block) => state.block() == *block,
            Kind::State(wanted) => state == *wanted,
            Kind::Properties { block, properties } => state.block() == *block && have(properties),
            Kind::Tag { blocks: all, properties, .. } => all.contains(&state.block()) && have(properties),
            Kind::Predicate { id, .. } => match id.strip_prefix("modonomicon:") {
                Some("air") => blocks.is_air(state),
                Some("non_solid") => !blocks.is_solid(state),
                _ => return Err(format!("No predicated registered for id {id}")),
            },
        })
    }

    pub fn counts(&self) -> bool {
        match &self.kind {
            Kind::Any | Kind::Display => false,
            Kind::Predicate { counts, .. } => *counts,
            _ => true,
        }
    }

    /// `isPreviewRelevant`: there is something to build.
    pub fn matters(&self) -> bool {
        !matches!(self.kind, Kind::Any | Kind::Display)
    }
}

/// One block of a structure that stands somewhere, `SimulateResult`.
#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    pub at: Place,
    pub matcher: Arc<Matcher>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Multiblock {
    pub id: String,
    pub size: Place,
    /// The middle, that stands where a player clicks.
    pub offset: Place,
    /// In the original's order.
    pub blocks: Vec<(Place, Arc<Matcher>)>,
}

/// `Vec3i.hashCode`.
fn hash([x, y, z]: Place) -> i32 {
    y.wrapping_add(z.wrapping_mul(31)).wrapping_mul(31).wrapping_add(x)
}

impl Multiblock {
    pub fn read(id: &str, json: &Value, blocks: &dyn Blocks) -> Result<Multiblock> {
        let json = json.as_object().ok_or_else(|| format!("Not a JSON Object: {json}"))?;
        let wrong = |why: String| format!("Failed to decode multiblock: {why}");
        let kind = json::id(json, "type").map_err(wrong)?;
        let mut mapping: HashMap<char, Arc<Matcher>> = HashMap::new();
        for (key, matcher) in json::need_object(json, "mapping").map_err(wrong)? {
            let matcher = Arc::new(Matcher::read(object(matcher), blocks).map_err(wrong)?);
            let mut signs = key.chars();
            match (signs.next(), signs.next()) {
                (Some(sign), None) => _ = mapping.insert(sign, matcher),
                // Only the dense kind minds, the other one just never finds it.
                _ if kind == own("sparse") => {}
                _ => return Err(wrong(format!("Mapping key needs to be only 1 character: {key}"))),
            }
        }
        let pattern = json.get("pattern").ok_or_else(|| wrong("No key pattern".to_owned()))?;
        let mut made = match kind.as_str() {
            "modonomicon:dense" => Multiblock::dense(pattern, mapping, blocks)?,
            "modonomicon:sparse" => Multiblock::sparse(pattern, &mapping)?,
            _ => return Err(wrong(format!("Unknown multiblock type {kind}"))),
        };
        made.id = id.to_owned();
        Ok(made)
    }

    fn dense(pattern: &Value, mut mapping: HashMap<char, Arc<Matcher>>, blocks: &dyn Blocks) -> Result<Multiblock> {
        let layers: Vec<Vec<String>> = serde_json::from_value(pattern.clone()).map_err(|why| why.to_string())?;
        let layers: Vec<Vec<Vec<char>>> =
            layers.iter().map(|layer| layer.iter().map(|row| row.chars().collect()).collect()).collect();
        mapping.entry('_').or_insert_with(|| Arc::new(Matcher::any()));
        for sign in [' ', '0'] {
            mapping.entry(sign).or_insert_with(|| Arc::new(Matcher::air(blocks)));
        }
        let wide = layers.first().map_or(0, Vec::len);
        let deep = layers.iter().flatten().next().map_or(0, Vec::len);
        for layer in &layers {
            let odd = std::iter::once(layer.len()).filter(|len| *len != wide);
            if let Some(len) = odd.chain(layer.iter().map(Vec::len).filter(|len| *len != deep)).next() {
                return Err(format!("Inconsistent array length. Expected{wide}, got {len}"));
            }
        }
        let high = layers.len();
        let mut center = None;
        let mut all = Vec::with_capacity(wide * high * deep);
        #[allow(clippy::needless_range_loop)]
        for x in 0..wide {
            for y in 0..high {
                for z in 0..deep {
                    let sign = layers[high - y - 1][x][z];
                    let matcher = mapping.get(&sign).ok_or_else(|| format!("Character {sign} isn't mapped"))?;
                    let at = [x as i32, y as i32, z as i32];
                    if sign == '0' && center.replace(at).is_some() {
                        return Err("A structure can't have two centers".to_owned());
                    }
                    all.push((at, matcher.clone()));
                }
            }
        }
        Ok(Multiblock {
            id: String::new(),
            size: [wide as i32, high as i32, deep as i32],
            offset: center.ok_or("A structure can't have no center")?,
            blocks: all,
        })
    }

    fn sparse(pattern: &Value, mapping: &HashMap<char, Arc<Matcher>>) -> Result<Multiblock> {
        let mut all: Vec<(Place, Arc<Matcher>)> = Vec::new();
        for (key, places) in object(pattern) {
            let mut signs = key.chars();
            let (Some(sign), None) = (signs.next(), signs.next()) else {
                return Err(format!("Pattern key needs to be only 1 character: {key}"));
            };
            let matcher = mapping.get(&sign).ok_or_else(|| format!("Missing matcher mapping for key {key}"))?;
            let places: Vec<Vec<i32>> = serde_json::from_value(places.clone()).map_err(|why| why.to_string())?;
            for place in places {
                let place: Place = place
                    .try_into()
                    .map_err(|place: Vec<i32>| format!("Expected block position array of size 3, got {}", place.len()))?;
                match all.iter_mut().find(|old| old.0 == place) {
                    Some(old) => old.1 = matcher.clone(),
                    None => all.push((place, matcher.clone())),
                }
            }
        }
        let side = |axis: usize| {
            let along = || all.iter().map(|block| block.0[axis]);
            Some(along().max()? - along().min()? + 1)
        };
        let size = [side(0), side(1), side(2)];
        let [Some(x), Some(y), Some(z)] = size else {
            return Err("No data given to sparse multiblock!".to_owned());
        };
        let blocks = order::open_hash_map_by(all, |place| hash(*place));
        Ok(Multiblock { id: String::new(), size: [x, y, z], offset: [0; 3], blocks })
    }

    /// `getBlockState` of a place in the structure. None is air.
    pub fn shown_at(&self, place: Place, ticks: i64, blocks: &dyn Blocks) -> Option<BlockState> {
        self.blocks.iter().find(|block| block.0 == place)?.1.shown(ticks, blocks)
    }

    /// `simulate`. `view` is how a book shows it: one block higher.
    pub fn stand(&self, anchor: Place, rotation: Rotation, view: bool, from_corner: bool) -> Vec<Spot> {
        let [x, y, z] = self.offset;
        let off = if from_corner { [0; 3] } else { rotation.turn([-x, -y + i32::from(view), -z]) };
        let blocks = self.blocks.iter().map(|(place, matcher)| {
            let turned = rotation.turn(*place);
            Spot { at: std::array::from_fn(|axis| anchor[axis] + off[axis] + turned[axis]), matcher: matcher.clone() }
        });
        blocks.collect()
    }

    /// `validate`: how it stands in the world with its middle at `anchor`.
    pub fn validate(&self, anchor: Place, world: &dyn Fn(Place) -> BlockState, blocks: &dyn Blocks) -> Result<Option<Rotation>> {
        for rotation in Rotation::ALL {
            let mut whole = true;
            for spot in self.stand(anchor, rotation, false, false) {
                if !spot.fits(rotation, world, blocks)? {
                    whole = false;
                    break;
                }
            }
            if whole {
                return Ok(Some(rotation));
            }
        }
        Ok(None)
    }
}

impl Spot {
    /// `test`.
    pub fn fits(&self, rotation: Rotation, world: &dyn Fn(Place) -> BlockState, blocks: &dyn Blocks) -> Result<bool> {
        self.matcher.fits(blocks.rotated(world(self.at), rotation.back()), blocks)
    }
}

/// Every structure. An error stops the whole loading, as in the original.
pub fn load(files: &[(String, Value)], blocks: &dyn Blocks) -> Result<HashMap<String, Arc<Multiblock>>> {
    let all = files.iter().map(|(id, json)| Ok((id.clone(), Arc::new(Multiblock::read(id, json, blocks)?))));
    all.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Nothing but names: a block is known when somebody asked for it before.
    struct Names;
    impl Blocks for Names {
        fn parse(&self, _: &str) -> Option<BlockState> {
            None
        }
        fn default_of(&self, _: BlockKey) -> BlockState {
            unreachable!()
        }
        fn tag(&self, _: &str) -> Option<Vec<BlockKey>> {
            None
        }
        fn property(&self, _: BlockState, _: &str) -> Option<String> {
            None
        }
        fn is_air(&self, _: BlockState) -> bool {
            false
        }
        fn is_solid(&self, _: BlockState) -> bool {
            false
        }
        fn rotated(&self, state: BlockState, _: Rotation) -> BlockState {
            state
        }
    }

    fn read(json: Value) -> Result<Multiblock> {
        Multiblock::read("a:b", &json, &Names)
    }

    #[test]
    fn a_dense_one_stands_around_its_middle() {
        let made = read(json!({
            "type": "modonomicon:dense", "mapping": {"d": {"type": "modonomicon:display"}},
            "pattern": [["_0", "__", "__"], ["dd", "dd", "dd"]]
        }));
        let made = made.unwrap();
        assert_eq!((made.size, made.offset, made.blocks.len()), ([3, 2, 2], [0, 1, 1], 12));
        assert_eq!(made.blocks[0], ([0; 3], Arc::new(Matcher { display: None, kind: Kind::Display })));
        let places = |rotation, view| -> Vec<Place> {
            made.stand([10, 20, 30], rotation, view, false).iter().map(|spot| spot.at).collect()
        };
        // The middle is the fourth one: x 0, y 1, z 1.
        for rotation in Rotation::ALL {
            assert_eq!(places(rotation, false)[3], [10, 20, 30]);
            assert_eq!(places(rotation, true)[3], [10, 21, 30]);
        }
        assert_eq!(places(Rotation::None, false)[0], [10, 19, 29]);
        assert_eq!(places(Rotation::Clockwise, false)[0], [11, 19, 30]);
    }

    #[test]
    fn a_wrong_one_is_told() {
        let dense = |pattern: Value| {
            read(json!({"type": "modonomicon:dense", "mapping": {}, "pattern": pattern})).map(|_| ()).unwrap_err()
        };
        assert_eq!(dense(json!([["__"]])), "A structure can't have no center");
        assert_eq!(dense(json!([["00"]])), "A structure can't have two centers");
        assert_eq!(dense(json!([["0x"]])), "Character x isn't mapped");
        assert!(dense(json!([["0_"], ["_"]])).starts_with("Inconsistent array length"));
        assert!(read(json!({"type": "modonomicon:sparse", "mapping": {}, "pattern": {}})).is_err());
        assert!(read(json!({"type": "modonomicon:other", "mapping": {}, "pattern": {}})).is_err());
    }

    #[test]
    fn a_block_is_read_up_to_what_belongs_to_it() {
        assert_eq!(block_text("a:b[c=d, e=f]{x:1}"), ("a:b", "[c=d, e=f]"));
        assert_eq!(block_text("stone{x}"), ("stone", ""));
        let two = vec![("c".to_owned(), "d".to_owned()), ("e".to_owned(), "f".to_owned())];
        assert_eq!(properties("[c=d, e=f]"), Ok(two));
        assert!(properties("[c]").is_err());
    }
}
