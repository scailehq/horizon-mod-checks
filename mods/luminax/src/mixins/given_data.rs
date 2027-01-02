// `LuminaxBlockEntity.loadAdditional`: of the data a block comes with, it keeps the colour and forgets what it doesn't know.
fn given_data(level: &mut GameLevel<'_>, pos: BlockPos, nbt: &mut horizon_core::nbt::Compound) {
    let block = level.world.block(pos.x, pos.y, pos.z);
    if level.registry.state(block).is_some_and(|state| ::mod_luminax::places_luminax(&state.name)) {
        let id = nbt.get(&"id".into()).cloned();
        *nbt = ::mod_luminax::loaded(nbt);
        if let Some(id) = id {
            nbt.insert("id".into(), id);
        }
    }
}
