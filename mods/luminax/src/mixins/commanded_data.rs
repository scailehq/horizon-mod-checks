// `LuminaxBlockEntity.loadAdditional`, as in `given_data`, for a block that a command puts down with its data.
fn commanded_data(game: &mut Game<'_>, pos: [i32; 3], tag: &mut Tag) {
    let ours = matches!(
        game.world.block_entities.get(&(pos[0], pos[1], pos[2])),
        Some(BlockEntity::Mod(entity)) if entity.id() == ::mod_luminax::BLOCK_ENTITY
    );
    if ours && let Tag::Compound(data) = tag {
        *data = ::mod_luminax::loaded(data);
    }
}
