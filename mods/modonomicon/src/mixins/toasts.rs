// Hands the game our messages in the corner, and reads its files again when the server asked for that.
fn toasts(game: &mut Game<'_>) {
    use crate::game::api_values::TryIntoEngine;
    if ::mod_modonomicon::engine::wants_reload() {
        game.reload_packs();
    }
    let there = &game.adv.toasts;
    let new = ::mod_modonomicon::engine::new_toasts(|number| there.iter().any(|toast| toast.last_changed == number));
    for (number, title) in new {
        let Ok(title) = title.try_into_engine(&()) else { continue };
        game.add_advancement_toast(Toast {
            icon: ItemStack::new("minecraft:air", 0),
            frame: Frame::Task,
            title,
            description: None,
            slide: Slide::default(),
            slot: None,
            recipes: Vec::new(),
            changed: false,
            // Only a message about recipes uses it. Here it tells which one of ours this is.
            last_changed: number,
        });
    }
}
