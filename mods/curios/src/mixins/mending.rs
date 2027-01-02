fn mending(amount: u32) -> ::core::ops::ControlFlow<u32> {
    let _ = amount;
    // What is left after something worn was mended goes to the player, as in the original.
    match ::mod_curios::events::mended() {
        ::core::option::Option::Some(left) => ::core::ops::ControlFlow::Break(left),
        ::core::option::Option::None => ::core::ops::ControlFlow::Continue(()),
    }
}
