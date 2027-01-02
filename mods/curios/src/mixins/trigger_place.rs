// The middle of the block the player is in, as the original looks at it.
fn trigger_place(conditions: &Value, me: &EntityView, world: &dyn adv::World) -> ::core::ops::ControlFlow<Result<bool, CriterionTestError>> {
    if !::mod_curios::server::own_trigger() {
        return ::core::ops::ControlFlow::Continue(());
    }
    let middle = [me.position[0].floor() + 0.5, me.position[1].floor() + 0.5, me.position[2].floor() + 0.5];
    if adv::location(&conditions["location"], middle, world) { ::core::ops::ControlFlow::Continue(()) } else { ::core::ops::ControlFlow::Break(Ok(false)) }
}
