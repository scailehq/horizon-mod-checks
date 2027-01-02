// Just before JEI may start: its list needs what every mod adds to the creative tabs, and Horizon only asks some of them when a player opens
// the creative inventory. In Java JEI fills the tabs itself each time it starts.
fn tabs(game: &mut Game<'_>) {
    game.creative_screen.invalidate_build();
    game.refresh_creative_tabs();
}
