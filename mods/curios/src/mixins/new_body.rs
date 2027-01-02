// The new body of a player gets the bonuses back of what they wear. This runs the game's own function first (the second
// time it comes here it goes on), because what it does at its end would leave them out.
fn new_body(resources: &MotionResources, guest: &mut Guest) -> ::core::ops::ControlFlow<bool> {
    ::std::thread_local! {
        static INSIDE: ::std::cell::Cell<bool> = const { ::std::cell::Cell::new(false) };
    }
    let given = ::mod_curios::server::given(guest.uuid);
    if given.is_empty() || INSIDE.get() {
        return ::core::ops::ControlFlow::Continue(());
    }
    INSIDE.set(true);
    let made = initialize(resources, guest);
    INSIDE.set(false);
    if let Some(motion) = guest.motion.as_mut() {
        let live = &mut motion.attributes;
        for (name, modifier) in given {
            let operation = match modifier.operation {
                ::mod_api::AttributeOperation::AddMultipliedBase => ::horizon_world::attributes::Operation::AddMultipliedBase,
                ::mod_api::AttributeOperation::AddMultipliedTotal => ::horizon_world::attributes::Operation::AddMultipliedTotal,
                _ => ::horizon_world::attributes::Operation::AddValue,
            };
            let Ok(bonus) = ::horizon_world::attributes::Modifier::new(&modifier.id.to_string(), modifier.amount, operation) else { continue };
            let Some(key) = live.key(&name) else { continue };
            if let Ok(Some(handle)) = live.get_instance(Some(key)) {
                let _ = live.edit(&handle, |value, observer| value.add_or_update_transient(bonus, observer));
            }
        }
    }
    ::core::ops::ControlFlow::Break(made)
}
