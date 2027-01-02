//! What other mods draw on the body and on the own arm for what is worn: `ICurioRenderer`, `CuriosLayer` and
//! `CuriosClientEvents.renderHand`. Curios itself draws nothing there.
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, RwLock};

use mod_api::{
    BlockEntityDrawContext, ClientHost, EntityLayers, EntityRenderLayer, EntityRenderState, ItemKey, ItemStack, LayerTarget, PosedParts,
};

use crate::client;
use crate::inventory::Worn;
use crate::rules::Slot;
use crate::settings;

/// How an item looks when it's worn. Register it with [`register`], before the game loads its pictures: in the mod's own
/// `register` hook, for example.
#[allow(unused_variables)]
pub trait Drawing: Send + Sync + 'static {
    /// `render`. `draw` is in the model's own frame already: down is +y, the front is towards -z, in blocks.
    /// Leave `draw` as it was found: `push` first and `pop` after.
    fn on_body(
        &self,
        stack: &ItemStack,
        slot: Slot<'_>,
        entity: &EntityRenderState,
        parts: Option<&PosedParts>,
        draw: &mut dyn BlockEntityDrawContext,
    ) {
    }
    /// `renderFirstPersonHand`: on the arm the player sees of themselves, when that hand is empty or holds a map.
    fn on_own_arm(&self, host: &dyn ClientHost, stack: &ItemStack, slot: Slot<'_>, left: bool, draw: &mut dyn BlockEntityDrawContext) {}
}

/// As what a worn thing is drawn on the body. The drawing still gets the thing that is really worn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawnAs {
    Itself,
    /// With the drawing of this item.
    Item(ItemKey),
    Nothing,
}

#[derive(Clone, Default)]
struct Drawings {
    by_item: HashMap<ItemKey, Arc<dyn Drawing>>,
    choices: Vec<fn(&ItemStack) -> DrawnAs>,
}

impl Drawings {
    fn of(&self, stack: &ItemStack) -> Option<&Arc<dyn Drawing>> {
        self.by_item.get(&stack.item())
    }

    fn on_body(&self, stack: &ItemStack) -> Option<&Arc<dyn Drawing>> {
        match self.choices.iter().map(|choice| choice(stack)).find(|drawn| *drawn != DrawnAs::Itself) {
            None | Some(DrawnAs::Itself) => self.of(stack),
            Some(DrawnAs::Item(item)) => self.by_item.get(&item),
            Some(DrawnAs::Nothing) => None,
        }
    }
}

static DRAWINGS: LazyLock<RwLock<Arc<Drawings>>> = LazyLock::new(Default::default);

fn all() -> Arc<Drawings> {
    DRAWINGS.read().unwrap_or_else(|broken| broken.into_inner()).clone()
}

fn change(change: impl FnOnce(&mut Drawings)) {
    change(Arc::make_mut(&mut DRAWINGS.write().unwrap_or_else(|broken| broken.into_inner())));
}

/// `ICurioRenderer.register`. The last one that's registered for an item counts.
pub fn register(item: ItemKey, drawing: Arc<dyn Drawing>) {
    change(|drawings| _ = drawings.by_item.insert(item, drawing));
}

/// For a mod that makes items look like other ones. `choice` is asked about each worn thing in every picture, so it has to
/// be quick. The first answer that isn't [`DrawnAs::Itself`] counts. Only the body asks, not the own arm: in Java such a
/// mod changes `CuriosLayer`.
pub fn choose(choice: fn(&ItemStack) -> DrawnAs) {
    change(|drawings| drawings.choices.push(choice));
}

/// Every item that has a drawing.
pub fn items() -> Vec<ItemKey> {
    all().by_item.keys().copied().collect()
}

/// `ICurioRenderer.getOrNull`.
pub fn of(stack: &ItemStack) -> Option<Arc<dyn Drawing>> {
    all().of(stack).cloned()
}

/// Everything that shows on somebody, in the order it's drawn. In each slot the cosmetic goes first, also when the eye is
/// closed; what is really worn only shows with an open eye.
pub fn shown(worn: &Worn) -> impl Iterator<Item = (Slot<'_>, &ItemStack)> {
    worn.handlers.iter().flat_map(|handler| {
        (0..handler.size()).filter_map(move |index| {
            let visible = handler.is_drawn(index);
            let cosmetic = handler.cosmetics.get(index);
            let stack = cosmetic.or_else(|| handler.stacks.get(index).filter(|_| visible))?;
            Some((Slot { id: &handler.id, wearer: None, index: index as i32, cosmetic: cosmetic.is_some(), visible }, stack))
        })
    })
}

struct Layer;

impl EntityRenderLayer for Layer {
    fn submit(&self, entity: &EntityRenderState, parts: Option<&PosedParts>, draw: &mut dyn BlockEntityDrawContext) -> Result<(), String> {
        let Some(worn) = client::worn(entity.id).filter(|_| settings::draws()) else { return Ok(()) };
        let drawings = all();
        let mut is_ready = false;
        for (slot, stack) in shown(&worn) {
            let Some(drawing) = drawings.on_body(stack) else { continue };
            if !is_ready {
                draw.push();
                draw.model_frame();
                is_ready = true;
            }
            drawing.on_body(stack, slot, entity, parts, draw);
        }
        if is_ready {
            draw.pop();
        }
        Ok(())
    }
}

/// `addEntityLayers`: everything alive gets the layer. When no mod draws anything, nothing gets it, and it costs nothing.
pub fn add_layers(layers: &mut dyn EntityLayers) {
    if all().by_item.is_empty() {
        return;
    }
    let layer = Arc::new(Layer);
    let living = layers.entity_types().into_iter().filter(|kind| kind != "minecraft:player" && layers.is_living(kind));
    let targets: Vec<LayerTarget> =
        living.map(LayerTarget::Entity).chain(layers.player_models().into_iter().map(LayerTarget::Player)).collect();
    for target in targets {
        if let Err(refusal) = layers.add(target, layer.clone()) {
            // Horizon has no layers on an armour stand and the ender dragon yet.
            log::debug!("{}: {refusal}", crate::ID);
        }
    }
}

/// `renderHand`.
pub fn own_arm(host: &dyn ClientHost, player: u32, left: bool, draw: &mut dyn BlockEntityDrawContext) {
    let drawings = all();
    if drawings.by_item.is_empty() {
        return;
    }
    let Some(worn) = client::worn(player).filter(|_| settings::draws()) else { return };
    draw.push();
    for (slot, stack) in shown(&worn) {
        if let Some(drawing) = drawings.of(stack) {
            drawing.on_own_arm(host, stack, Slot { wearer: host.entity(player), ..slot }, left, draw);
        }
    }
    draw.pop();
}

#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::Identifier;
    use mod_api::prelude::*;
    use mod_api::testing::FakeHost;

    use crate::inventory::Handler;
    use crate::slots::SlotType;

    #[test]
    fn a_cosmetic_hides_what_is_worn_and_shows_with_a_closed_eye() {
        let mut host = FakeHost::new();
        let id = Identifier::parse("minecraft:stick").unwrap();
        let _ = host.registries.resolve_items([id.clone()]);
        let stick = host.item_key(&id).unwrap();
        let stack = |count| ItemStack::new(stick, count).unwrap();
        let mut worn = Worn { handlers: vec![Handler::new(&SlotType { id: "ring".into(), size: 4, ..SlotType::default() })], ..Worn::default() };
        let ring = &mut worn.handlers[0];
        ring.stacks.now = vec![Some(stack(1)), Some(stack(2)), Some(stack(3)), None];
        ring.cosmetics.now = vec![None, Some(stack(12)), None, Some(stack(14))];
        ring.renders = vec![true, true, false, false];
        let seen: Vec<_> = shown(&worn).map(|(slot, stack)| (slot.index, stack.count(), slot.cosmetic, slot.visible)).collect();
        assert_eq!(seen, [(0, 1, false, true), (1, 12, true, true), (3, 14, true, false)]);
    }

    #[test]
    fn another_mod_can_pick_the_drawing_for_the_body() {
        struct Plain;
        impl Drawing for Plain {}
        let mut host = FakeHost::new();
        let ids = ["minecraft:stick", "minecraft:apple"].map(|id| Identifier::parse(id).unwrap());
        let _ = host.registries.resolve_items(ids.clone());
        let [stick, apple] = ids.map(|id| host.item_key(&id).unwrap());
        let (sticks, apples): (Arc<dyn Drawing>, Arc<dyn Drawing>) = (Arc::new(Plain), Arc::new(Plain));
        let mut drawings = Drawings::default();
        drawings.by_item.insert(stick, sticks.clone());
        let stack = |item, count| ItemStack::new(item, count).unwrap();
        let is = |found: Option<&Arc<dyn Drawing>>, one: &Arc<dyn Drawing>| found.is_some_and(|it| Arc::ptr_eq(it, one));
        assert!(is(drawings.on_body(&stack(stick, 1)), &sticks));
        assert!(drawings.on_body(&stack(apple, 1)).is_none());
        drawings.choices.push(|stack| if stack.count() == 2 { DrawnAs::Nothing } else { DrawnAs::Itself });
        drawings.choices.push(|stack| if stack.count() == 3 { DrawnAs::Item(stack.item()) } else { DrawnAs::Itself });
        assert!(is(drawings.on_body(&stack(stick, 1)), &sticks));
        assert!(drawings.on_body(&stack(stick, 2)).is_none());
        assert!(is(drawings.on_body(&stack(stick, 3)), &sticks));
        assert!(is(drawings.of(&stack(stick, 2)), &sticks), "the own arm doesn't ask");
        drawings.by_item.insert(apple, apples.clone());
        assert!(is(drawings.on_body(&stack(apple, 3)), &apples));
    }
}
