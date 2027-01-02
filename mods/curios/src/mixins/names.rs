fn names(game: &Game<'_>, command: &CommandInvocation) {
    if command.literals.first().is_some_and(|name| name == "curios") {
        ::mod_curios::commands::shown(crate::game::native_hooks::fnr_curios_worn::names(game));
    }
}
