// The answers of the mods' blocks are kept by each thread for itself, and Horizon doesn't give them to the thread of a
// region. This does, once for each thread and again after `/reload`.
fn region_blocks(game: &mut Game<'_>) {
    ::std::thread_local! {
        static GIVEN: ::std::cell::Cell<usize> = const { ::std::cell::Cell::new(0) };
    }
    let items = game.items();
    let these = ::std::ptr::from_ref(items) as usize;
    if GIVEN.get() == these {
        return;
    }
    let blocks = game.pack.assets.registry;
    let known = ::mod_api::__private::KnownIds {
        block: &|id| blocks.default_state(id).is_some(),
        item: &|id| items.items.contains_key(id),
    };
    if ::mod_api::__private::resolve_parts(&items.block_tags, &items.item_tags, known).is_ok() {
        GIVEN.set(these);
    }
}
