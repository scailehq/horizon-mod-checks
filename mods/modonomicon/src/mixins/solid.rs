fn solid(tables: &BlockTables<'_>, state: BlockStateId) -> ::core::ops::ControlFlow<Option<bool>> {
    if ::mod_modonomicon::engine::asks_solid() {
        return ::core::ops::ControlFlow::Break(Some(tables.behaviours.is_solid(state)));
    }
    if ::mod_modonomicon::engine::asks_picked() {
        let plant = tables.behaviours.data(state);
        let potted = plant.is(horizon_world::level::classes::Class::FlowerPot).then_some(plant.link).flatten();
        let potted = potted.map(|block| &*tables.behaviours.block_data(block).item).filter(|item| *item != "minecraft:air");
        let item = potted.unwrap_or(&tables.facts.get(state).pick_item);
        ::mod_modonomicon::engine::tell_picked(if item == "minecraft:air" { "" } else { item });
        return ::core::ops::ControlFlow::Break(None);
    }
    ::core::ops::ControlFlow::Continue(())
}
