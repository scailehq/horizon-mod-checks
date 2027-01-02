// An animal on a page of a book stands and looks as in Java, which Horizon doesn't let a mod say.
fn posing(mob: &mut Mob, body: f32) -> ::core::ops::ControlFlow<()> {
    let Some(pose) = ::mod_modonomicon::engine::animal() else { return ::core::ops::ControlFlow::Continue(()) };
    mob.previous = mob.position;
    (mob.body_yaw, mob.previous_body_yaw) = (body + pose.body, body + pose.body);
    (mob.head_yaw, mob.previous_head_yaw) = (body + pose.head, body + pose.head);
    (mob.head_pitch, mob.previous_head_pitch) = (pose.pitch, pose.pitch);
    // The original draws ten ticks later than now, and the game adds one.
    mob.age = 9;
    mob.extra.model_scale = 0.0;
    // A new one is still shut, whatever its data says.
    if &*mob.kind.id == "minecraft:shulker" {
        mob.anim.v[0] = 0.0;
    }
    ::mod_modonomicon::engine::tell_size([mob.width(), mob.height()]);
    ::core::ops::ControlFlow::Break(())
}
