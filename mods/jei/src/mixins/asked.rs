// Before the players of a level do their tick, on a server and alone: moves the recipes and gives the items that players asked for.
fn asked(game: &mut Game<'_>) {
    crate::game::lan_crafting::fnr_jei_fill::tick(game);
}
