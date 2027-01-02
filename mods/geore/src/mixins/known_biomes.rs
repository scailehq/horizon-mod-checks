// As the function itself, but with our biome modifiers too.
fn known_biomes(
    resources: &std::path::Path,
    base: &Arc<horizon_client::biome::Biomes>,
    enabled: &[&horizon_client::datapack::DataPack],
) -> ::core::ops::ControlFlow<Arc<horizon_client::biome::Biomes>> {
    let (mut overrides, _) = horizon_client::datapack::worldgen_overrides(enabled, |_| true);
    let (files, filters) = horizon_client::datapack::layered_pack_files(enabled, &["neoforge"]);
    let files = files.into_iter().map(|(pack, file)| {
        let text = pack.read(&file).and_then(|bytes| String::from_utf8(bytes).ok());
        (file, text)
    });
    let packed = ::mod_geore::growing::packed(files, |file| filters.iter().any(|filter| filter.hides_file(file)));
    for (file, text) in packed {
        overrides.set(::mod_geore::growing::PACKED, &file, text);
    }
    let allows = |file: &str| {
        let saved = ::std::fs::read(resources.join("biome-modifiers.json")).unwrap_or_default();
        let saved = ::serde_json::from_slice::<::serde_json::Value>(&saved).unwrap_or_default();
        let mods = saved["enabled_mods"].as_array().into_iter().flatten().filter_map(|id| id.as_str());
        ::horizon_world::conditions::LoadConditions::new(mods).allows(&::serde_json::from_str(file).unwrap_or_default())
    };
    let (ours, wrong) =
        ::mod_geore::growing::modifiers(overrides.entries(::mod_geore::growing::PACKED), allows);
    for wrong in wrong {
        ::log::warn!("GeOre: {wrong}");
    }
    let mut modifiers: Vec<[String; 3]> = ::mod_api::__private::biome_modifier_declarations()
        .iter()
        .filter_map(|other| Some([other.id.split_once(':')?.0.to_owned(), other.file(), other.json()]))
        .collect();
    modifiers.extend(ours);
    let modified = match horizon_client::mod_content::biome_modifiers_over_packs(resources, &overrides, &modifiers) {
        Ok(modified) => modified,
        Err(error) => {
            log::warn!("Horizon: biome modifiers over data packs: {error}");
            None
        }
    };
    let overrides = modified.unwrap_or(overrides);
    let packed: Vec<(String, serde_json::Value)> = overrides
        .entries("biomes")
        .filter_map(|(id, json)| Some((id.to_owned(), serde_json::from_str(json).ok()?)))
        .collect();
    ::core::ops::ControlFlow::Break(match packed.is_empty() {
        true => base.clone(),
        false => Arc::new(base.with_packs(packed.iter().map(|(id, biome)| (id.as_str(), biome)))),
    })
}
