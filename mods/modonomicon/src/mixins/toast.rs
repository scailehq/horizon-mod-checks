// Draws one of our messages in the corner in place of one about an advancement.
fn toast(game: &Game<'_>, batch: &mut HudBatch, index: usize, y: f32) -> ::core::ops::ControlFlow<()> {
    let toast = &game.adv.toasts[index];
    if toast.is_recipe() || toast.last_changed == 0 {
        return ::core::ops::ControlFlow::Continue(());
    }
    let x = batch.width - 160.0 * toast.slide.portion;
    ::mod_modonomicon::engine::draws_toast(toast.last_changed, [x, y]);
    game.native_gui_layer_draw(::mod_modonomicon::engine::TOAST, batch);
    ::core::ops::ControlFlow::Break(())
}
