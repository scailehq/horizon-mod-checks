// `LuminaxBlockEntity.loadAdditional` when `/data` or `/execute store` changes the block: it reads the colour, forgets what it
// doesn't know, and tells the blocks beside it.
fn colour_by_command(game: &mut Game<'_>, at: &DataRef, tag: &Tag) -> ::core::ops::ControlFlow<R<()>> {
    use ::core::ops::ControlFlow::{Break, Continue};
    ::std::thread_local! {
        static INSIDE: ::std::cell::Cell<bool> = const { ::std::cell::Cell::new(false) };
    }
    let DataRef::Block(pos) = at else {
        return Continue(());
    };
    let key = (pos[0], pos[1], pos[2]);
    let ours = |game: &mut Game<'_>| {
        matches!(
            game.world.block_entities.get(&key),
            Some(BlockEntity::Mod(entity)) if entity.id() == ::mod_luminax::BLOCK_ENTITY
        )
    };
    if INSIDE.get() || !ours(game) {
        return Continue(());
    }
    // Horizon does its own work first, by the same function.
    INSIDE.set(true);
    let done = game.set_data_of(at, tag.clone());
    INSIDE.set(false);
    if done.is_err() || !ours(game) {
        return Break(done);
    }
    if let Some(BlockEntity::Mod(entity)) = game.world.block_entities.get_mut(&key) {
        entity.nbt = ::mod_luminax::loaded(&entity.nbt);
    }
    game.mark_block_entity_updated(key);
    let block = game.world.block(pos[0], pos[1], pos[2]);
    let at = horizon_core::position::BlockPos::new(pos[0], pos[1], pos[2]);
    game.with_level(|behaviour, level, ticks| {
        behaviour.neighbour_update(
            level,
            ticks,
            at,
            behaviour.block(block),
            ::mod_api::NeighbourUpdate::Neighbours,
        );
    });
    let _ = game.process_level_events();
    Break(Ok(()))
}
