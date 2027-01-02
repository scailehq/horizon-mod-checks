//! Which geodes grow in new ground. As in the original, a world goes by what the switches said when it was opened.
use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

use serde_json::{Value, json};

use crate::ID;
use crate::ores::{PLACES, SWITCHES};
use crate::settings;

/// The name under which the mixins `opened_packs`, `chosen_packs` and `known_biomes` keep what a world's data packs say about geodes.
pub const PACKED: &str = "geore_biome_modifiers";

/// What a pack's filter leaves of one of our files.
const NOTHING: &str = r#"{"type":"neoforge:none"}"#;

/// Which switches are on in the open world. Nothing while none is open.
static OPEN: Mutex<Option<Vec<bool>>> = Mutex::new(None);

/// Whether budding blocks can be picked up in the open world. Nothing while none is open.
static MOVABLE: Mutex<Option<bool>> = Mutex::new(None);

/// Whether budding blocks can be picked up in the world being opened, or in the one that is open. The original looks at the
/// switch once for each world, so a change while playing counts from the next time, also after `/reload`.
pub fn movable() -> bool {
    let open = *MOVABLE.lock().unwrap_or_else(PoisonError::into_inner);
    open.unwrap_or_else(|| settings::is_on(settings::MOVABLE))
}

/// Which switches are on now, in the order of `SWITCHES`.
fn switched_on() -> Vec<bool> {
    (0..SWITCHES.len()).map(|switch| settings::is_on(settings::switch(switch))).collect()
}

/// The file of the original that says where a geode grows.
fn file(name: &str) -> String {
    format!("data/{ID}/neoforge/biome_modifier/{name}.json")
}

/// Our own files.
fn files() -> impl Iterator<Item = String> {
    PLACES.iter().map(|(name, ..)| file(name))
}

/// Whether a file of a data pack is a biome modifier, of any mod.
fn is_modifier(file: &str) -> bool {
    let inside = file.strip_prefix("data/").and_then(|rest| rest.split_once('/'));
    inside.is_some_and(|(_, rest)| rest.starts_with("neoforge/biome_modifier/") && rest.ends_with(".json"))
}

/// Whether a pack's biome modifier is ours to read: one in the place of our own files, or one of our type. Horizon reads no
/// others from a data pack yet.
fn is_ours(file: &str, text: &str) -> bool {
    file.starts_with(&format!("data/{ID}/"))
        || serde_json::from_str::<Value>(text).is_ok_and(|says| says["type"] == "geore:add_config_features")
}

/// Of the files in a world's data packs, from the lowest pack to the highest, the ones that say where geodes grow. Ours lie below
/// every pack, so any pack's filter can hide them.
pub fn packed(
    files_of_packs: impl Iterator<Item = (String, Option<String>)>,
    hidden: impl Fn(&str) -> bool,
) -> BTreeMap<String, String> {
    let mut packed: BTreeMap<_, _> =
        files().filter(|file| hidden(file)).map(|file| (file, NOTHING.to_owned())).collect();
    for (file, text) in files_of_packs.filter(|(file, _)| is_modifier(file)) {
        // One that can't be read says nothing that makes sense, and `modifiers` tells so.
        let text = text.unwrap_or_default();
        if is_ours(&file, &text) {
            packed.insert(file, text);
        } else {
            // A higher pack's file takes the place of a lower one's, also when it's no longer about geodes.
            packed.remove(&file);
        }
    }
    packed
}

/// A pack's biome modifier in words Horizon knows. The original's type adds its features while its switch is on, and a switch
/// nobody knows counts as off (`ConfigFeature.getByName`).
fn known(text: &str, on: &[bool]) -> Result<Option<String>, String> {
    let mut says: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
    if says["type"] != "geore:add_config_features" {
        return Ok(Some(text.to_owned()));
    }
    let Some(ore) = says["enabledConfig"].as_str() else {
        return Err("No key enabledConfig".into());
    };
    let switch = SWITCHES.iter().position(|(other, ..)| *other == ore);
    if !switch.is_some_and(|switch| on[switch]) {
        return Ok(None);
    }
    says["type"] = json!("neoforge:add_features");
    Ok(Some(says.to_string()))
}

/// The biome modifiers that count for the world being opened, or for the one that is open: the mod, the file's name and what it
/// says. `packed` are the files and texts of the world's data packs: one in the place of ours replaces it, others come beside
/// them. `allows` tells whether the conditions in a file hold: the game reads them, and its `Value` is another than ours. Also what can't be read.
pub fn modifiers<'a>(
    packed: impl Iterator<Item = (&'a str, &'a str)>,
    allows: impl Fn(&str) -> bool,
) -> (Vec<[String; 3]>, Vec<String>) {
    let on = OPEN.lock().unwrap_or_else(PoisonError::into_inner).clone().unwrap_or_else(switched_on);
    let is_on = |ore: &str| SWITCHES.iter().position(|(other, ..)| *other == ore).is_some_and(|switch| on[switch]);
    // By path and then by mod, as the game goes through a registry's files.
    let mut all = BTreeMap::new();
    let place = |file: &str| {
        let (_, rest) = file.split_once('/').unwrap_or_default();
        let (space, path) = rest.split_once('/').unwrap_or_default();
        (path.to_owned(), space.to_owned())
    };
    for (name, ore, biomes, feature) in &PLACES {
        let modifier = is_on(ore).then(|| {
            json!({
                "type": "neoforge:add_features",
                "biomes": biomes,
                "features": feature,
                "step": "local_modifications",
            })
            .to_string()
        });
        all.insert(place(&file(name)), modifier);
    }
    let mut wrong = Vec::new();
    for (file, text) in packed {
        let left_out = serde_json::from_str::<Value>(text)
            .is_ok_and(|says| says.get("neoforge:conditions").is_some() && !allows(text));
        let modifier = match known(text, &on) {
            _ if left_out => None,
            Ok(modifier) => modifier,
            Err(error) => {
                wrong.push(format!("{file}: {error}"));
                None
            }
        };
        all.insert(place(file), modifier);
    }
    let all = all.into_iter().filter_map(|((path, space), text)| {
        let file = format!("data/{space}/{path}");
        Some([space, file, text?])
    });
    (all.collect(), wrong)
}

/// A world opened: its geodes and what can be picked up stay as they are now.
pub fn keep() {
    *OPEN.lock().unwrap_or_else(PoisonError::into_inner) = Some(switched_on());
    *MOVABLE.lock().unwrap_or_else(PoisonError::into_inner) = Some(settings::is_on(settings::MOVABLE));
}
/// The world closed.
pub fn let_go() {
    *OPEN.lock().unwrap_or_else(PoisonError::into_inner) = None;
    *MOVABLE.lock().unwrap_or_else(PoisonError::into_inner) = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_world_goes_by_the_switches_as_they_were_when_it_opened() {
        let _alone = settings::tests::alone();
        let coal = settings::switch(SWITCHES.iter().position(|(ore, ..)| *ore == "coal").unwrap());
        let grows = || {
            let (all, _) = modifiers([].into_iter(), |_| true);
            all.iter().any(|[_, file, _]| file.ends_with("/coal_geode.json"))
        };
        let before = settings::number(coal);
        settings::set(coal, 1.0);
        assert!(grows());
        keep();
        settings::set(coal, 0.0);
        assert!(grows());
        let_go();
        assert!(!grows());
        keep();
        settings::set(coal, 1.0);
        assert!(!grows());
        let_go();
        settings::set(coal, before);
    }

    #[test]
    fn a_world_goes_by_the_switch_for_moving_as_it_was_when_it_opened() {
        let _alone = settings::tests::alone();
        let before = settings::number(settings::MOVABLE);
        let_go();
        settings::set(settings::MOVABLE, 0.0);
        keep();
        settings::set(settings::MOVABLE, 1.0);
        assert!(!movable());
        let_go();
        assert!(movable());
        let_go();
        settings::set(settings::MOVABLE, before);
    }

    /// What a world's own data pack says about geodes counts, as in the original.
    #[test]
    fn a_data_pack_changes_where_geodes_grow() {
        let _alone = settings::tests::alone();
        let coal = settings::switch(SWITCHES.iter().position(|(ore, ..)| *ore == "coal").unwrap());
        let before = settings::number(coal);
        settings::set(coal, 1.0);
        let with = |file: &str, text: &str, allows: bool| {
            assert!(is_modifier(file));
            let (all, wrong) = modifiers([(file, text)].into_iter(), |_| allows);
            let said = all.iter().position(|[_, other, _]| other == file);
            (all.len(), said, said.map(|at| all[at][2].clone()), wrong.len())
        };
        let plain = modifiers([].into_iter(), |_| true).0.len();
        let ours = file("coal_geode");
        let own = "data/a/neoforge/biome_modifier/coal_geode2.json";
        // A pack's filter hides ours, a file in a pack comes on top, and the highest pack wins.
        let taken = packed([].into_iter(), |file| file.ends_with("/coal_geode.json"));
        assert_eq!(taken, BTreeMap::from([(ours.clone(), NOTHING.to_owned())]));
        let two = |last: &str| {
            let first = r#"{"type":"geore:add_config_features"}"#;
            let files = [(own.to_owned(), Some(first.to_owned())), (own.to_owned(), Some(last.to_owned())), (ours.clone(), None)];
            packed(files.into_iter(), |_| false)
        };
        assert_eq!(two(NOTHING).len(), 1);
        assert_eq!(two(r#"{"type":"geore:add_config_features","a":1}"#).len(), 2);
        assert_eq!(two(NOTHING)[&ours], "");
        // Not at all, or somewhere else.
        assert_eq!(with(&ours, NOTHING, true).2.as_deref(), Some(NOTHING));
        let moved = r#"{"type":"neoforge:add_features","biomes":"minecraft:desert","features":"geore:coal_geode","step":"local_modifications"}"#;
        assert_eq!(with(&ours, moved, true).2.as_deref(), Some(moved));
        // The original's own type listens to its switch.
        let typed = moved.replace("neoforge:add_features", "geore:add_config_features");
        let asks = |ore: &str| typed.replace("{\"type", &format!("{{\"enabledConfig\":\"{ore}\",\"type"));
        assert!(is_ours(own, &asks("coal")) && !is_ours(own, moved) && is_ours(&ours, moved));
        let (many, at, text, wrong) = with(own, &asks("coal"), true);
        assert_eq!((many, wrong), (plain + 1, 0));
        assert!(text.unwrap().contains("neoforge:add_features"));
        // Right behind ours, as the game sorts them.
        let place = modifiers([].into_iter(), |_| true).0.iter().position(|[_, other, _]| *other == ours);
        assert_eq!(at, place.map(|at| at + 1));
        settings::set(coal, 0.0);
        assert_eq!(with(own, &asks("coal"), true), (plain - 1, None, None, 0));
        // It says where, switched off or not.
        assert_eq!(with(&ours, moved, true).0, plain);
        settings::set(coal, 1.0);
        assert_eq!(with(own, &asks("nonsense"), true), (plain, None, None, 0));
        assert_eq!(with(own, &typed, true), (plain, None, None, 1));
        // A file whose conditions don't hold isn't there, and hides ours all the same.
        let maybe = moved.replace("{\"type", "{\"neoforge:conditions\":[],\"type");
        assert_eq!(with(&ours, &maybe, false).0, plain - 1);
        assert_eq!(with(&ours, &maybe, true).0, plain);
        settings::set(coal, before);
    }
}
