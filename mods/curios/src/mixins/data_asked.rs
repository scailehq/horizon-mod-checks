fn data_asked(game: &mut Game<'_>, target: Target) -> ::core::ops::ControlFlow<Option<Tag>> {
    crate::game::native_hooks::fnr_curios_worn::with_worn(game, Some(target), move |game| game.command_target_nbt(target))
}
