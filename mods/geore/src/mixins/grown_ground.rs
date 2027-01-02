// As the function itself, but with our biome modifiers too, and kept under a name that says which.
fn grown_ground(
    dir: &::std::path::Path,
    overrides: &::horizon_world::worldgen::overrides::WorldgenOverrides,
    registry: &'static BlockRegistry,
) -> ::core::ops::ControlFlow<crate::Result<Arc<GeneratorData>>> {
    let Some(root) = dir.parent() else {
        return ::core::ops::ControlFlow::Continue(());
    };
    let allows = |file: &str| {
        let saved = ::std::fs::read(root.join("biome-modifiers.json")).unwrap_or_default();
        let saved = ::serde_json::from_slice::<::serde_json::Value>(&saved).unwrap_or_default();
        let mods = saved["enabled_mods"].as_array().into_iter().flatten().filter_map(|id| id.as_str());
        ::horizon_world::conditions::LoadConditions::new(mods).allows(&::serde_json::from_str(file).unwrap_or_default())
    };
    let (ours, wrong) =
        ::mod_geore::growing::modifiers(overrides.entries(::mod_geore::growing::PACKED), allows);
    for wrong in wrong {
        ::log::warn!("GeOre: {wrong}");
    }
    let mut name = overrides.clone();
    for [id, file, _] in &ours {
        name.add_tag("biome_tags", file, id, String::from("{}"));
    }
    let mut cache = SHARED_DATA.lock().unwrap_or_else(::std::sync::PoisonError::into_inner);
    let kept = cache.iter().find(|(path, other, data)| {
        path == dir && *other == name && ::std::ptr::eq(data.registry(), registry)
    });
    if let Some((_, _, data)) = kept {
        return ::core::ops::ControlFlow::Break(Ok(data.clone()));
    }
    let _step = crate::spans::startup::step("worldgen.data");
    let started = ::std::time::Instant::now();
    let mut modifiers: Vec<[String; 3]> = ::mod_api::__private::biome_modifier_declarations()
        .iter()
        .filter_map(|other| Some([other.id.split_once(':')?.0.to_owned(), other.file(), other.json()]))
        .collect();
    modifiers.extend(ours);
    let modified = match crate::mod_content::biome_modifiers_over_packs(root, overrides, &modifiers) {
        Ok(modified) => modified,
        Err(error) => {
            ::log::warn!("Horizon: biome modifiers over data packs: {error}");
            None
        }
    };
    let data = match GeneratorData::load_with(dir, registry, modified.as_ref().unwrap_or(overrides)) {
        Ok(data) => data,
        Err(error) => return ::core::ops::ControlFlow::Break(Err(error.into())),
    };
    ::log::info!("Horizon: worldgen data loaded in {:?}", started.elapsed());
    for warning in data.warnings() {
        ::log::warn!("Horizon: data pack worldgen: {warning}");
    }
    if cache.iter().filter(|(_, other, _)| !other.is_empty()).count() >= SHARED_WITH_PACKS
        && let Some(oldest) = cache.iter().position(|(_, other, _)| !other.is_empty())
    {
        cache.remove(oldest);
    }
    cache.push((dir.to_owned(), name, data.clone()));
    ::core::ops::ControlFlow::Break(Ok(data))
}
