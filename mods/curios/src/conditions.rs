//! `neoforge:conditions`: whether a data file counts in this game at all. Horizon asks them for the game's own files, and hands a mod its files
//! as they are (nightly-2026-12-29-fbf1ec3). The names are those of the NeoForge the original runs on.
use mod_api::serde_json::Value;
use mod_api::{Host, Identifier};

pub const KEY: &str = "neoforge:conditions";

/// What the conditions ask about the game.
pub trait Game {
    fn has_mod(&self, id: &str) -> bool;
    fn has_entry(&self, registry: &str, id: &str) -> bool;
    fn is_tag_empty(&self, registry: &str, tag: &str) -> bool;
    /// None when there is no such flag at all.
    fn has_flag(&self, flag: &str) -> Option<bool>;
}

/// Whether a file counts. An error when its conditions can't be read, and then it doesn't count either.
pub fn hold(game: &dyn Game, file: &Value) -> Result<bool, String> {
    let Some(conditions) = file.get(KEY) else { return Ok(true) };
    all(game, conditions).map(|answers| answers.into_iter().all(|yes| yes))
}

/// Every one is read, also behind the one that decides.
fn all(game: &dyn Game, list: &Value) -> Result<Vec<bool>, String> {
    list.as_array().ok_or("its conditions are no list")?.iter().map(|one| test(game, one)).collect()
}

fn field<'a>(condition: &'a Value, name: &str) -> Result<&'a Value, String> {
    condition.get(name).ok_or_else(|| format!("a condition without \"{name}\""))
}

fn text<'a>(value: &'a Value, name: &str) -> Result<&'a str, String> {
    value.as_str().ok_or_else(|| format!("\"{name}\" of a condition is no text"))
}

/// A full name, `minecraft:` in front when there is none.
fn name(value: &Value, what: &str) -> Result<String, String> {
    let said = text(value, what)?;
    Identifier::parse(said).map(|id| id.to_string()).map_err(|_| format!("a condition names {said}, which is no name"))
}

fn registry(condition: &Value) -> Result<String, String> {
    condition.get("registry").map_or_else(|| Ok("minecraft:item".into()), |registry| name(registry, "registry"))
}

fn test(game: &dyn Game, condition: &Value) -> Result<bool, String> {
    let kind = name(field(condition, "type")?, "type")?;
    Ok(match kind.as_str() {
        "neoforge:always" => true,
        "neoforge:never" => false,
        "neoforge:not" => !test(game, field(condition, "value")?)?,
        "neoforge:and" => all(game, field(condition, "values")?)?.into_iter().all(|yes| yes),
        "neoforge:or" => all(game, field(condition, "values")?)?.into_iter().any(|yes| yes),
        "neoforge:mod_loaded" => game.has_mod(text(field(condition, "modid")?, "modid")?),
        "neoforge:registered" => game.has_entry(&registry(condition)?, &name(field(condition, "value")?, "value")?),
        "neoforge:tag_empty" => game.is_tag_empty(&registry(condition)?, &name(field(condition, "tag")?, "tag")?),
        "neoforge:feature_flags_enabled" => flags(game, field(condition, "flags")?)?,
        _ => return Err(format!("no condition is called {kind}")),
    })
}

fn flags(game: &dyn Game, list: &Value) -> Result<bool, String> {
    let list = list.as_array().filter(|flags| !flags.is_empty()).ok_or("a condition needs a list of flags")?;
    let mut answer = true;
    for flag in list {
        let flag = name(flag, "flags")?;
        answer &= game.has_flag(&flag).ok_or_else(|| format!("no flag is called {flag}"))?;
    }
    Ok(answer)
}

/// The game that is running.
pub struct Running<'a>(pub &'a dyn Host);

impl Game for Running<'_> {
    fn has_mod(&self, id: &str) -> bool {
        // These two are mods as well in the original's game.
        matches!(id, "minecraft" | "neoforge") || self.0.mods().get(id).is_some()
    }
    fn has_entry(&self, registry: &str, id: &str) -> bool {
        let added = || registry == "minecraft:attribute" && crate::attributes::added(id).is_some();
        self.0.registry_entry(registry, id).is_some() || added()
    }
    fn is_tag_empty(&self, registry: &str, tag: &str) -> bool {
        let entries = self.0.registry_entries(registry).unwrap_or_default();
        let holds = |id: &Identifier| self.0.registry_entry(registry, &id.to_string()).and_then(|entry| self.0.registry_entry_in_tag(&entry, tag));
        !entries.iter().any(|id| holds(id) == Some(true))
    }
    fn has_flag(&self, flag: &str) -> Option<bool> {
        const ALL: [&str; 4] = ["minecraft:vanilla", "minecraft:trade_rebalance", "minecraft:redstone_experiments", "minecraft:minecart_improvements"];
        ALL.contains(&flag).then(|| {
            let world = self.0.level("minecraft:overworld").and_then(|level| level.enabled_features(self.0));
            world.map_or(flag == ALL[0], |flags| flags.contains(flag))
        })
    }
}

#[cfg(test)]
#[path = "conditions_tests.rs"]
mod tests;
