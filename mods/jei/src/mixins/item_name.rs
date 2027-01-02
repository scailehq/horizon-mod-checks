// The first thing the game does for an item's tooltip. When JEI asked, it gets the pictures too.
fn item_name(game: &Game<'_>, item: &ItemStack) {
    crate::game::stations::fnr_jei_images::whole(game, item);
}
