//! The six blocks: the colour each one keeps, and how it is shown.
use crate::wand::{self, WHITE};
use crate::BLOCK_ENTITY;
use mod_api::{
    BlockAndTintGetter, BlockEntityEvent, BlockEntityPart, BlockEntityUpdateTagEvent, BlockMetadata, BlockPart, BlockState,
    BlockTintSource, Compound, LevelRef, LevelSide, MirrorEvent, RotateEvent, ServerHost, SetPlacedByEvent, Tag, WorldgenHost,
};

/// In the original's order.
pub const BLOCKS: [&str; 6] = [
    "luminax:luminax_block",
    "luminax:luminax_stair",
    "luminax:luminax_slab",
    "luminax:luminax_wall",
    "luminax:luminax_pressure_plate",
    "luminax:luminax_button",
];

pub fn is_luminax(id: &str) -> bool {
    BLOCKS.contains(&id)
}

/// Everything a block saves: its colour, and what every block keeps of its item, which Java also writes when it is nothing.
pub fn everything(colour: i32, of_item: Compound) -> Compound {
    let mut data = wand::saved(colour);
    data.insert("components".into(), Tag::Compound(of_item));
    data
}

/// `LuminaxBlockEntity`: a colour, white until it gets another.
pub struct Coloured;

// What the blocks do is in `Placed`.
#[mod_api::horizon_part]
impl BlockPart for Coloured {}

#[mod_api::horizon_part]
impl BlockEntityPart for Coloured {
    fn block_entity(&self, _: LevelSide, _: &mut BlockEntityEvent<'_>) -> Option<Compound> {
        Some(everything(WHITE, Compound::new()))
    }

    fn block_entity_update_tag(&self, event: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        Some(wand::saved(wand::read(&event.entity.nbt)))
    }
}

/// `LuminaxBlockEntity.setColor`: another colour is saved, sent, and told to the blocks beside it.
pub fn set_colour(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], colour: i32) {
    let Some(entity) = host.block_entity(level, pos) else {
        return;
    };
    let now = entity.data(host).map_or(WHITE, |data| wand::read(&data));
    if now != colour && entity.merge_data(host, wand::saved(colour)) == Ok(true) {
        wand::tell_neighbours(host, level, pos);
    }
}

/// `LuminaxHolder.setPlacedBy`: the wand in either hand gives a placed block its colour.
pub struct Placed;

#[mod_api::horizon_part]
impl BlockPart for Placed {
    fn set_placed_by(&self, host: &mut dyn ServerHost, event: &mut SetPlacedByEvent<'_>) {
        let Some(entity) = host.block_entity(event.level, event.pos) else {
            return;
        };
        if entity.kind(host).is_none_or(|kind| kind.id(host) != BLOCK_ENTITY) {
            return;
        }
        let Some(player) = event.placer.and_then(|placer| placer.uuid(host)) else {
            return;
        };
        if let Some((_, wand)) = wand::held_by(host, player)
            && let Some(colour) = wand::colour_of(&wand)
        {
            set_colour(host, event.level, event.pos, colour);
        }
    }

    // A structure that is turned or mirrored: Horizon turns the block as the stone one it is made after, which knows no `lit`.
    fn rotate(&self, host: &dyn WorldgenHost, event: &mut RotateEvent<'_>) {
        *event.rotated = as_bright(host, event.state, *event.rotated);
    }

    fn mirror(&self, host: &dyn WorldgenHost, event: &mut MirrorEvent<'_>) {
        *event.mirrored = as_bright(host, event.state, *event.mirrored);
    }
}

/// `turned` glows when `state` did.
fn as_bright(host: &dyn WorldgenHost, state: BlockState, turned: BlockState) -> BlockState {
    host.state_property(state, "lit").and_then(|lit| host.state_with_property(turned, "lit", &lit)).unwrap_or(turned)
}

/// The colour of the grey textures: the block's own, white in an item or a minecart.
pub struct Tint;

impl BlockTintSource for Tint {
    fn color(&self, _: &BlockState, _: &dyn BlockMetadata) -> u32 {
        0xFFFF_FFFF
    }

    fn color_in_world(&self, _: &BlockState, _: &dyn BlockMetadata, level: &dyn BlockAndTintGetter, pos: [i32; 3]) -> u32 {
        0xFF00_0000 | level.model_data(pos).map_or(WHITE, wand::read) as u32
    }
}
