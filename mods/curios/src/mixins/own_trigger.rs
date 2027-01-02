fn own_trigger(registry: &str, name: &str) -> ::core::ops::ControlFlow<bool> {
    if registry == "minecraft:trigger_type" && name == "curios:equip_curio" { ::core::ops::ControlFlow::Break(true) } else { ::core::ops::ControlFlow::Continue(()) }
}
