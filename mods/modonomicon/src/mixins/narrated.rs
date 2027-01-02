fn narrated(game: &Game<'_>) {
    if game.native_mod_screen.as_deref() == Some(::mod_modonomicon::ID) {
        ::mod_modonomicon::spoken::keyboard_used_last(game.narration.input_type().is_keyboard());
        horizon_client::widgets::begin_screen(|| horizon_client::widgets::ScreenInfo::new(::mod_modonomicon::ID, ""));
    }
}
