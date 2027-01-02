// Before anything of JEI runs, it hears how the game runs something that may fail. The first time is what counts.
fn careful() {
    ::mod_jei::log::set_contain(|run| ::horizon_client::crash::contain(run));
}
