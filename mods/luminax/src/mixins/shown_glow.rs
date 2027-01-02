// The same as `placed_glow`, for what a player sees between their click and the server's answer.
fn shown_glow(placed: Option<DryPlace>, game: &mut Game<'_>, stack: &ItemStack) -> Option<DryPlace> {
    let (pos, mut blocks) = placed?;
    if ::mod_luminax::places_luminax(&stack.item) {
        let other = game.with_hand(crate::game::Hand::Off, |game| game.held().cloned());
        let other = other.and_then(|stack| crate::game::api_values::TryIntoApi::try_into_api(&stack).ok());
        if let Some(glows) = ::mod_luminax::glow_from(other.as_ref()) {
            let glows = if glows { "true" } else { "false" };
            let registry = game.pack.assets.registry;
            for (at, state) in &mut blocks {
                if *at == pos && let Some(lit) = game.with_props(*state, &[("lit", glows)]) {
                    *state = super::super::block_items::item_block_state_in(registry, lit, stack);
                }
            }
        }
    }
    Some((pos, blocks))
}
