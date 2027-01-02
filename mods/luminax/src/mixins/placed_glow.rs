// `LuminaxHolder.getStateForPlacement`: the wand in the off hand gives the placed block its glow. The game has just set the
// block; what the item itself says about its state comes after this, as in the original.
fn placed_glow(
    state: BlockStateId,
    game: &mut Game<'_>,
    pos: [i32; 3],
    stack: &ItemStack,
) -> ::core::ops::ControlFlow<horizon_client::Result<BlockStateId>> {
    use ::core::ops::ControlFlow::{Break, Continue};
    if !::mod_luminax::places_luminax(&stack.item) {
        return Continue(());
    }
    // A second slab in the same block: `item_data` gives it this back.
    let there = match game.world.block_entities.get(&(pos[0], pos[1], pos[2])) {
        Some(BlockEntity::Mod(entity)) if entity.id() == ::mod_luminax::BLOCK_ENTITY => Some(entity.nbt.clone()),
        _ => None,
    };
    ::mod_luminax::remember(pos, there);
    let other = game.with_hand(crate::game::Hand::Off, |game| game.held().cloned());
    let other = other.and_then(|stack| crate::game::api_values::TryIntoApi::try_into_api(&stack).ok());
    let Some(glows) = ::mod_luminax::glow_from(other.as_ref()) else {
        return Continue(());
    };
    match game.with_props(state, &[("lit", if glows { "true" } else { "false" })]) {
        Some(lit) if lit != state => Break(
            game.level_set_with_flags(pos, lit, ::horizon_world::level::flags::UPDATE_CLIENTS).map(|_| lit),
        ),
        _ => Continue(()),
    }
}
