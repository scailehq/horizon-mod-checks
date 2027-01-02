//! A Luminax block inside a frame of FramedBlocks keeps its colour and glow: the original's `compat.framedblocks`.
//! Only built when FramedBlocks is there.
use crate::wand;
use framedblocks::camo::{self, Camo, CamoKind};
use mod_api::{BlockState, Compound, Hand, Host, HostBlockStates, Identifier, ItemStack, PlayerRef, ServerHost, Tag};

/// The one block that goes in a frame with its colour. The other five aren't whole blocks.
const BLOCK: &str = "luminax:luminax_block";

struct Coloured;

pub fn register() {
    camo::register(Coloured);
}

/// `applyWandModifiers` and `createContainer`: `camo` as `wand` makes it, or as a new block without one.
fn with(host: &dyn Host, mut camo: Camo, wand: Option<&ItemStack>) -> Camo {
    let colour = wand.and_then(wand::colour_of).unwrap_or(wand::WHITE);
    let glows = wand.and_then(wand::glow_of).unwrap_or(false);
    if wand.is_some()
        && let Ok(state) = camo.state.with(&host.block_states(), "lit", if glows { "true" } else { "false" })
    {
        camo.state = state;
    }
    camo.data = Compound::new();
    camo.data.insert("color".into(), Tag::Int(colour));
    camo.data.insert("light".into(), Tag::Byte(i8::from(glows)));
    camo
}

impl CamoKind for Coloured {
    fn id(&self) -> &str {
        BLOCK
    }

    fn takes(&self, host: &dyn Host, stack: &ItemStack) -> bool {
        Identifier::parse(BLOCK).ok().and_then(|id| host.item_key(&id)) == Some(stack.item())
    }

    fn valid(&self, host: &dyn Host, state: BlockState) -> bool {
        host.block_key(BLOCK) == Some(state.block()) && host.block_in_tag(state.block(), "framedblocks:blacklisted") != Some(true)
    }

    fn made(&self, host: &mut dyn ServerHost, player: PlayerRef, camo: Camo) -> Camo {
        let wand = wand::held_by(host, player.uuid()).map(|(_, wand)| wand);
        with(host, camo, wand.as_ref())
    }

    /// A camo whose colour or glow isn't there, or is no number, can't be read (`LuminaxCamoContainerFactory.CODEC`).
    fn valid_saved(&self, host: &dyn Host, camo: &Camo) -> bool {
        let number = |name: &str| camo.data.get(&name.into()).and_then(wand::whole).is_some();
        self.valid(host, camo.state) && number("color") && number("light")
    }

    /// `LuminaxCamoContainerFactory.CODEC`: the two numbers, and nothing else.
    fn kept(&self, data: Compound) -> Compound {
        let number = |name: &str| match data.get(&name.into()) {
            // A codec cuts what is behind the point off, where the game's own reading rounds down.
            Some(Tag::Float(value)) => f32::from_bits(*value) as i32,
            Some(Tag::Double(value)) => f64::from_bits(*value) as i32,
            tag => tag.and_then(wand::whole).unwrap_or(0),
        };
        let light = i8::from(number("light") as i8 != 0);
        [("color".into(), Tag::Int(number("color"))), ("light".into(), Tag::Byte(light))].into()
    }

    fn clicked(&self, host: &dyn Host, _: PlayerRef, _: Hand, stack: &ItemStack, camo: &Camo) -> Option<Camo> {
        wand::is_wand(stack).then(|| with(host, camo.clone(), Some(stack)))
    }

    fn tints(&self, camo: &Camo) -> Option<Vec<u32>> {
        Some(vec![wand::read(&camo.data) as u32 & 0xFF_FFFF])
    }
}
