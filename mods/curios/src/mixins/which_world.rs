fn which_world(world: Option<&Path>) {
    if let Some(world) = world {
        ::mod_curios::files::world_opens(world);
    }
}
