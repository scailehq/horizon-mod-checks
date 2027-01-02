// `BlockEntity.saveWithoutMetadata` always writes what a block kept of its item, also when that is nothing. When Horizon saves a
// chunk it leaves an empty one out for a mod's block, so after a restart it was gone from what `/data` shows.
fn empty_parts(block: &str, tag: &mut Tag) {
    if ::mod_luminax::places_luminax(block)
        && let Tag::Compound(data) = tag
    {
        data.entry("components".into()).or_insert_with(|| Tag::Compound(Default::default()));
    }
}
