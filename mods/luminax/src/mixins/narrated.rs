// What Java's narrator reads when the colour picker opens: its title, and how to use a screen. The picker's own parts say
// nothing there either.
fn narrated(game: &Game<'_>) {
    if game.native_mod_screen.as_deref() == Some(::mod_luminax::ID) {
        horizon_client::widgets::begin_screen(|| {
            horizon_client::widgets::ScreenInfo::new(::mod_luminax::ID, "Color Picker")
        });
    }
}
