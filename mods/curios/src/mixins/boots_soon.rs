// The body of a player on the server asks this just before it looks at their boots, and the function around both can't be
// changed. See `boots.rs`.
fn boots_soon(game: &Game<'_>) {
    crate::game::native_hooks::fnr_curios_worn::boots_soon(game);
}
