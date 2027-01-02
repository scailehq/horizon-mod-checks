fn tag_query(game: &mut Game<'_>, id: i32) -> ::core::ops::ControlFlow<Option<horizon_core::nbt::Tag>> {
    crate::game::native_hooks::fnr_curios_worn::with_worn(game, None, move |game| game.level_entity_tag(id))
}
