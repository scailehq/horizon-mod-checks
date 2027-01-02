//! Luminax for Horizon: six glowing blocks in any colour, and the wand that gives them one.
//!
//! A port of Satherov's Luminax (LGPL-3.0), with the parts it uses of their SathLib. `PORT.md` says what is ported how.
use mod_api::{
    ClientHost, ClientTickPreEvent, ComponentTypesEvent, Flow, Hooks, InputKeyEvent, ItemStack, RegisterBlockTintSourcesEvent,
    Registrar, RegistrationContext, RenderFramePreEvent, ScreenCharTypedPreEvent, ScreenKeyPressedPreEvent,
    ScreenMouseButtonPressedPreEvent, ScreenMouseButtonReleasedPreEvent, ScreenMouseDraggedPreEvent, ScreenRenderPostEvent,
    TintLayer,
};
use std::sync::Arc;

mod blocks;
mod colour;
#[cfg(feature = "framedblocks")]
mod framed;
mod keys;
mod picker;
mod wand;

pub const ID: &str = "luminax";
/// The original's name for what every block keeps its colour in.
pub const BLOCK_ENTITY: &str = "luminax:glass_tile";

/// Whether the item `id` places one of the six blocks. For the mixins about placing.
pub fn places_luminax(id: &str) -> bool {
    blocks::is_luminax(id)
}

/// Whether a block placed with `other` in the off hand glows; `None` when that isn't a wand that says so.
pub fn glow_from(other: Option<&ItemStack>) -> Option<bool> {
    wand::is_wand(other?).then(|| wand::glow_of(other?))?
}

/// What a block keeps of the `data` it is given: its colour, and what every block keeps of its item.
pub fn loaded(data: &mod_api::Compound) -> mod_api::Compound {
    let of_item = match data.get(&"components".into()) {
        Some(mod_api::Tag::Compound(parts)) => parts.clone(),
        _ => mod_api::Compound::new(),
    };
    blocks::everything(wand::read(data), of_item)
}

thread_local! {
    /// Where a block is being placed, and what the block that was already there saves.
    static THERE: std::cell::RefCell<Option<([i32; 3], mod_api::Compound)>> = const { std::cell::RefCell::new(None) };
}

/// Keeps what the block at `pos` saves while an item is placed in it.
pub fn remember(pos: [i32; 3], saved: Option<mod_api::Compound>) {
    THERE.set(saved.map(|saved| (pos, saved)));
}

/// What was kept for the block at `pos`, once.
pub fn recall(pos: [i32; 3]) -> Option<mod_api::Compound> {
    THERE.take().filter(|(at, _)| *at == pos).map(|(_, saved)| saved)
}

#[derive(Default)]
struct Mod {
    keys: keys::Keys,
}

#[mod_api::horizon_mod]
impl Hooks for Mod {
    fn register(&self, registrar: &mut dyn Registrar, _: &RegistrationContext) {
        for id in blocks::BLOCKS {
            let block = registrar.block_key(id);
            registrar.block_part(block, blocks::Placed);
        }
        let kind = registrar.block_entity_type("glass_tile").blocks(&blocks::BLOCKS).build();
        registrar.block_entity_part(&kind, blocks::Coloured).expect("the mod's own block entity");
        let item = registrar.item_key(wand::WAND);
        wand::know(item);
        registrar.item_part(item, wand::Wand);
        self.keys.register(registrar);
        #[cfg(feature = "framedblocks")]
        framed::register();
    }

    fn component_types(&self, _: &RegistrationContext, event: &mut ComponentTypesEvent<'_>) {
        event.types.push("luminax:color".into());
        event.types.push("luminax:glowing".into());
    }

    fn register_block_tint_sources(&self, _: &RegistrationContext, event: &mut RegisterBlockTintSourcesEvent<'_>) {
        event.sources.register(vec![TintLayer::Source(Arc::new(blocks::Tint))], blocks::BLOCKS.map(Into::into).into());
    }

    fn input_key(&self, host: &mut dyn ClientHost, event: &mut InputKeyEvent<'_>) {
        self.keys.key(host, event);
    }

    fn client_tick_pre(&self, host: &mut dyn ClientHost, _: &mut ClientTickPreEvent) {
        self.keys.tick(host);
    }

    fn render_frame_pre(&self, host: &mut dyn ClientHost, _: &mut RenderFramePreEvent) {
        self.keys.frame(host);
    }

    fn screen_render_post(&self, host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
        self.keys.draw(host, event);
    }

    fn screen_mouse_button_pressed_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseButtonPressedPreEvent<'_>) -> Flow {
        self.keys.press(host, event)
    }

    fn screen_mouse_dragged_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseDraggedPreEvent<'_>) -> Flow {
        self.keys.drag(host, event)
    }

    fn screen_mouse_button_released_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseButtonReleasedPreEvent<'_>) -> Flow {
        self.keys.release(host, event)
    }

    fn screen_key_pressed_pre(&self, host: &dyn ClientHost, event: &mut ScreenKeyPressedPreEvent<'_>) -> Flow {
        self.keys.screen_key(host, event)
    }

    fn screen_char_typed_pre(&self, host: &dyn ClientHost, event: &mut ScreenCharTypedPreEvent<'_>) -> Flow {
        self.keys.character(host, event)
    }
}
