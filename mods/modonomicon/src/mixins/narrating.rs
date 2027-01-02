fn narrating(value: (), game: &Game<'_>) {
    use horizon_client::widgets::{self, Narratable};
    if game.native_mod_screen.as_deref() != Some(::mod_modonomicon::ID) {
        return;
    }
    let Some(spoken) = ::mod_modonomicon::spoken::take(widgets::narrating()) else {
        return;
    };
    widgets::screen_mut(|screen| screen.title = spoken.title.clone());
    for button in spoken.buttons {
        let rect = button.rect.map(|side| side as f32);
        let mut said = Narratable::button(button.name, rect, true)
            .key(1 + button.order as u64)
            .order(button.order)
            .hovered(button.hovered)
            .focused(button.focused);
        said.hint = button.hint;
        widgets::narratable(|| said);
    }
}
