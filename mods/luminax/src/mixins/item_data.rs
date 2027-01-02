// `BlockItem.updateCustomBlockEntityTag` and `BlockEntity.applyComponentsFromItemStack` for one of our blocks: it starts from what
// was there (`placed_glow` remembered it), and reads the item's data as any other.
fn item_data(
    game: &mut Game<'_>,
    pos: [i32; 3],
    stack: &ItemStack,
    game_master: bool,
) -> ::core::ops::ControlFlow<()> {
    use ::core::ops::ControlFlow::{Break, Continue};
    ::std::thread_local! {
        static INSIDE: ::std::cell::Cell<bool> = const { ::std::cell::Cell::new(false) };
    }
    if INSIDE.get() || !::mod_luminax::places_luminax(&stack.item) {
        return Continue(());
    }
    let key = (pos[0], pos[1], pos[2]);
    if let Some(before) = ::mod_luminax::recall(pos)
        && let Some(BlockEntity::Mod(entity)) = game.world.block_entities.get_mut(&key)
        && entity.id() == ::mod_luminax::BLOCK_ENTITY
    {
        entity.nbt = before;
    }
    INSIDE.set(true);
    game.apply_placed_item(pos, stack, game_master);
    INSIDE.set(false);
    if let Some(BlockEntity::Mod(entity)) = game.world.block_entities.get_mut(&key)
        && entity.id() == ::mod_luminax::BLOCK_ENTITY
    {
        entity.nbt = ::mod_luminax::loaded(&entity.nbt);
    }
    Break(())
}
