fn own_data_asked(game: &mut Game<'_>) -> ::core::ops::ControlFlow<Option<Tag>> {
    crate::game::native_hooks::fnr_curios_worn::with_worn(game, Some(Target::Player), |game| game.player_nbt())
}
