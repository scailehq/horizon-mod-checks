// Horizon's own control program, `horizon-ctl`, reads slots here. What the game gives for one it doesn't know is a spare place.
fn slot_copy(game: &mut Game<'_>, slot: usize) {
    if let Some(stack) = crate::game::remote::fnr_curios_playing::copy(game, slot) {
        game.scratch_slot = stack;
    }
}
