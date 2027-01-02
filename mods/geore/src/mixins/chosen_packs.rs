// As the function itself, but with what the data packs of a world that is being made say about where geodes grow.
fn chosen_packs(
    pack_dir: Option<&std::path::Path>,
    resources: &std::path::Path,
    data_packs: &[String],
    biomes: &horizon_client::biome::Biomes,
    additional: &[Arc<horizon_client::datapack::DataPack>],
) -> ::core::ops::ControlFlow<horizon_world::worldgen::overrides::WorldgenOverrides> {
    let empty = std::path::PathBuf::new();
    let packs = super::pack_finders::data_repository(pack_dir.unwrap_or(&empty), resources, additional);
    let enabled: Vec<_> =
        data_packs.iter().filter_map(|id| packs.iter().find(|pack| &pack.id == id)).collect();
    let (mut overrides, _) =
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
    ::core::ops::ControlFlow::Break(overrides)
}
