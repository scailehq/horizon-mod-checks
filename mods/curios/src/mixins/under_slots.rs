// Draws the slots itself, because it must know when that's over: until then another mod may have a slot show something else.
fn under_slots(game: &mut Game<'_>, batch: &mut HudBatch, left: f32, top: f32) -> ::core::ops::ControlFlow<()> {
    if !crate::game::native_hooks::fnr_curios_screen::under_slots(game, batch) {
        return ::core::ops::ControlFlow::Continue(());
    }
    game.draw_inventory_slots(batch, left, top);
    crate::game::remote::fnr_curios_playing::draws(false);
    ::core::ops::ControlFlow::Break(())
}
