// As the function itself, but with what the data packs of a world that opens say about where geodes grow.
fn opened_packs(
    world_root: &std::path::Path,
    resources: &std::path::Path,
    biomes: &horizon_client::biome::Biomes,
    enabled_features: &[String],
    saved: Option<&horizon_client::datapack::Selection>,
    additional: &[Arc<horizon_client::datapack::DataPack>],
) -> ::core::ops::ControlFlow<(horizon_world::worldgen::overrides::WorldgenOverrides, Vec<String>)> {
    let packs = super::pack_finders::data_repository(world_root, resources, additional);
    let enabled = horizon_client::datapack::enabled_ids(saved, &packs, enabled_features);
    let enabled: Vec<_> =
        enabled.iter().filter_map(|id| packs.iter().find(|pack| &pack.id == id)).collect();
    let (mut overrides, warnings) =
        horizon_client::datapack::worldgen_overrides_in(resources, &enabled, |biome| biomes.contains(biome));
    let (files, filters) = horizon_client::datapack::layered_pack_files(&enabled, &["neoforge"]);
    let files = files.into_iter().map(|(pack, file)| {
        let text = pack.read(&file).and_then(|bytes| String::from_utf8(bytes).ok());
        (file, text)
    });
    let packed = ::mod_geore::growing::packed(files, |file| filters.iter().any(|filter| filter.hides_file(file)));
    for (file, text) in packed {
        overrides.set(::mod_geore::growing::PACKED, &file, text);
    }
    ::core::ops::ControlFlow::Break((overrides, warnings))
}
