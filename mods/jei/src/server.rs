//! What JEI does on the server for players who cheat: `ServerCommandUtil` and `ServerConfig`.
use crate::config::file::{Folder, Sheet, sheet};
use crate::config::value::Kind;
use crate::log;
use mod_api::serde_json;
use mod_api::text::{TextClick, TextHover};
use mod_api::{ConfigPath, GameRuleValue, Identifier, ItemStack, PackType, PlayerRef, RandomSource, ServerHost, SoundSource, Tag, Text};
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex, PoisonError, RwLock};
use std::time::SystemTime;

sheet! {
    /// `jei-server.ini`: who may cheat with JEI.
    Settings, entries;
    /// Who may.
    permissions: Permissions = "permissions" {
        /// Operators.
        op: bool = true, "enableCheatModeForOp";
        /// Players in creative mode.
        creative: bool = true, "enableCheatModeForCreative";
        /// Players who may use `/give`.
        give: bool = false, "enableCheatModeForGive";
    }
}
const FILE: Sheet<Settings> = Sheet { name: "jei-server.ini", words: "jei.config.server", installed: false, entries, older: None };

static NOW: LazyLock<RwLock<Settings>> = LazyLock::new(RwLock::default);

fn now() -> Settings {
    NOW.read().unwrap_or_else(PoisonError::into_inner).clone()
}

/// The world's own files, and the game's `config` folder for the others.
struct Files<'a> {
    host: &'a dyn ServerHost,
    world: PathBuf,
}
const WORLD: &str = "world:";

impl Folder for Files<'_> {
    fn bytes(&self, name: &str) -> Result<Option<Vec<u8>>, String> {
        if let Some(name) = name.strip_prefix(WORLD) {
            return match std::fs::read(self.world.join(name)) {
                Ok(bytes) => Ok(Some(bytes)),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(error) => Err(error.to_string()),
            };
        }
        let path = ConfigPath::new(name).map_err(|error| error.to_string())?;
        let files = self.host.config_files();
        if files.stat(&path).map_err(|error| error.to_string())?.is_none() {
            return Ok(None);
        }
        files.read(&path).map(Some).map_err(|error| error.to_string())
    }
    fn write_bytes(&self, name: &str, bytes: &[u8]) -> bool {
        let done = match name.strip_prefix(WORLD) {
            Some(name) => {
                let path = self.world.join(name);
                path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&path, bytes)).map_err(|error| error.to_string())
            }
            None => ConfigPath::new(name).and_then(|path| self.host.config_files().write(&path, bytes)).map_err(|error| error.to_string()),
        };
        if let Err(why) = &done {
            log::error(format_args!("Failed to save config file {name}: {why}"));
        }
        done.is_ok()
    }
}

/// Reads the world's settings. It happens before players join.
pub(crate) fn load(host: &dyn ServerHost) {
    let Some(world) = host.world_dir() else {
        log::error(format_args!("The world's folder can't be found, so its settings aren't read"));
        return;
    };
    let words: mod_api::serde_json::Map<String, mod_api::serde_json::Value> = mod_api::serde_json::from_str(include_str!("../assets/jei/lang/en_us.json")).unwrap_or_default();
    let settings = read(&Files { host, world }, &|key| words.get(key)?.as_str().map(str::to_owned));
    *NOW.write().unwrap_or_else(PoisonError::into_inner) = settings;
    *WATCHED.lock().unwrap_or_else(PoisonError::into_inner) = (0, written(host));
}
/// Ticks since the last look, and when the file was written.
static WATCHED: Mutex<(u32, Option<SystemTime>)> = Mutex::new((0, None));
fn written(host: &dyn ServerHost) -> Option<SystemTime> {
    std::fs::metadata(host.world_dir()?.join(format!("serverconfig/jei/{}", FILE.name))).ok()?.modified().ok()
}
/// Once a second: changes in the file count while the server runs, as with the file watcher of the original.
pub(crate) fn watch(host: &dyn ServerHost) {
    let mut watched = WATCHED.lock().unwrap_or_else(PoisonError::into_inner);
    watched.0 += 1;
    if watched.0 < 20 {
        return;
    }
    watched.0 = 0;
    let time = written(host);
    if time.is_some() && time != watched.1 {
        drop(watched);
        load(host);
        log::info(format_args!("Read the changed server settings"));
    }
}
fn read(folder: &dyn Folder, words: &dyn Fn(&str) -> Option<String>) -> Settings {
    let own = format!("{WORLD}serverconfig/jei/{}", FILE.name);
    let older = [format!("{WORLD}serverconfig/jei-server.toml")];
    let new = folder.bytes(&own).is_ok_and(|bytes| bytes.is_none());
    let mut settings = FILE.load_from(folder, &format!("jei/server/world/default/{}", FILE.name), &own, words);
    if !new {
        return settings;
    }
    if let Some((name, text)) = older.iter().find_map(|name| Some((name, folder.read(name)?))) {
        take_over(name, &text, &mut settings);
        log::info(format_args!("Imported legacy JEI server config from '{name}' into '{own}'. The original file was preserved."));
    }
    folder.write(&own, &FILE.write(&settings, words));
    settings
}
/// `LegacyServerConfigMigration.read`: the three settings of an older JEI.
fn take_over(name: &str, text: &str, settings: &mut Settings) {
    let bare = |name: &str| {
        let name = name.trim();
        ['"', '\''].iter().find_map(|&quote| name.strip_prefix(quote)?.strip_suffix(quote)).unwrap_or(name).to_owned()
    };
    let mut right_part = false;
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or_default().trim();
        if let Some(part) = line.strip_prefix('[') {
            right_part = part.strip_suffix(']').is_some_and(|part| bare(part) == "cheat mode");
            continue;
        }
        let Some((key, value)) = line.split_once('=').filter(|_| right_part) else { continue };
        let permissions = &mut settings.permissions;
        let setting = match &*bare(key) {
            "enableCheatModeForOp" => &mut permissions.op,
            "enableCheatModeForCreative" => &mut permissions.creative,
            "enableCheatModeForGive" => &mut permissions.give,
            _ => continue,
        };
        match value.trim() {
            value if value.eq_ignore_ascii_case("true") => *setting = true,
            value if value.eq_ignore_ascii_case("false") => *setting = false,
            value => log::warn(format_args!("Ignoring invalid legacy JEI server config value '{key} = {value}' in '{name}'")),
        }
    }
}

/// `hasPermissionForCheatMode`.
pub(crate) fn may(host: &mut dyn ServerHost, player: PlayerRef) -> bool {
    let level = player.permission_level(host).unwrap_or(0);
    let creative = player.is_creative(host) == Some(true);
    let settings = now().permissions;
    allowed(&settings, creative, level, || host.commands().command_info("give").is_some_and(|give| level >= give.level))
}
fn allowed(settings: &Permissions, creative: bool, level: u8, give: impl FnOnce() -> bool) -> bool {
    if settings.creative && creative {
        true
    } else if settings.op {
        // `COMMANDS_GAMEMASTER`. Who isn't one isn't asked about `/give` any more.
        level >= 2
    } else {
        settings.give && give()
    }
}
/// `getAllowedCheatingMethods`.
pub(crate) fn who_may() -> Vec<String> {
    let settings = now().permissions;
    let all = [(settings.op, "op"), (settings.creative, "creative"), (settings.give, "give")];
    all.iter().filter(|(may, _)| *may).map(|(_, who)| format!("jei.chat.error.no.cheat.permission.{who}")).collect()
}

/// `giveToInventory`.
pub(crate) fn give(host: &mut dyn ServerHost, player: PlayerRef, stack: ItemStack) {
    match player.give_stack(host, stack.clone()) {
        Ok(()) => crate::net::given(player, stack),
        Err(why) => log::warn(format_args!("An item can't be given: {why:?}")),
    }
}
/// `setHotbarSlot`.
pub(crate) fn set_hotbar(host: &mut dyn ServerHost, player: PlayerRef, stack: ItemStack, slot: u32) {
    let there = player.inventory_slots(host).unwrap_or_default().into_iter().find(|(at, _)| *at == slot);
    if there.is_some_and(|(_, there)| there.count() == stack.count() && there.is_stackable_with(&stack)) {
        return;
    }
    if let Err(why) = player.set_inventory_slot(host, slot, Some(stack.clone())) {
        log::warn(format_args!("An item can't be put in the hotbar: {why:?}"));
        return;
    }
    if let (Some(level), Some(at)) = (player.level(host), player.entity().position(host)) {
        let pitch = level.with_random(host, |random| ((random.next_float() - random.next_float()) * 0.7 + 1.0) * 2.0);
        level.play_sound(host, "minecraft:entity.item.pickup", at, SoundSource::Players, 0.2, pitch.unwrap_or(2.0));
    }
    crate::net::given(player, stack);
}
/// `notifyGive`: what `/give` says, also to the other operators and in the log.
pub(crate) fn tell(host: &mut dyn ServerHost, player: PlayerRef, stack: &ItemStack, name: Option<Text>) {
    let name = name.unwrap_or_else(|| named(host, player));
    let words = Text::translate("commands.give.success.single", vec![Text::literal(stack.count().to_string()), shown(host, stack), name.clone()]);
    let rule = |id: &str| !matches!(host.game_rule(id), Ok(GameRuleValue::Bool(false)));
    let (says, logs) = (rule("minecraft:send_command_feedback"), rule("minecraft:log_admin_commands"));
    let mut others = Text::translate("chat.type.admin", vec![name, words.clone()]);
    others.style.color = Some("gray".into());
    others.style.italic = Some(true);
    if says {
        for other in host.players().server_players() {
            let line = if other == player { words.clone() } else { others.clone() };
            if other == player || other.permission_level(host).is_some_and(|level| level >= 2) {
                _ = other.tell(host, line);
            }
        }
    }
    if logs {
        log::info(format_args!("[{}]", others.render(host)));
    }
}
/// `Player.getDisplayName` without a team, for when the game didn't say it in time.
fn named(host: &dyn ServerHost, player: PlayerRef) -> Text {
    let name = player.name(host).unwrap_or_default();
    let mut text = Text::literal(name.clone());
    text.style.click = Some(TextClick::SuggestCommand(format!("/tell {name} ")));
    let id = player.uuid();
    text.style.hover = Some(TextHover::Entity { kind: "minecraft:player".into(), id: [(id >> 64) as u64, id as u64], name: Some(Box::new(Text::literal(name.clone()))) });
    text.style.insertion = Some(name);
    text
}
/// `ItemStack.getDisplayName`: the name in brackets, in its colour, and the item for who points at it.
fn shown(host: &dyn ServerHost, stack: &ItemStack) -> Text {
    let components = stack.components().map(|components| components.as_nbt().clone()).unwrap_or_default();
    let mut name = host.hover_name_text(stack).unwrap_or_default();
    if components.contains_key(&"minecraft:custom_name".into()) {
        name.style.italic = Some(true);
    }
    let rarity = components.get(&"minecraft:rarity".into()).cloned().or_else(|| host.item_default_component(stack.item(), "minecraft:rarity"));
    let mut rarity = match rarity {
        Some(Tag::String(rarity)) => match &*rarity.to_string_lossy() {
            "uncommon" => 1,
            "rare" => 2,
            "epic" => 3,
            _ => 0,
        },
        _ => 0,
    };
    if !stack.enchantments().is_empty() {
        rarity = [2, 2, 3, 3][rarity];
    }
    let mut all = Text::translate("chat.square_brackets", vec![name]);
    all.style.color = Some(["white", "yellow", "aqua", "light_purple"][rarity].into());
    all.style.hover = Some(TextHover::Item { id: stack.item().id(host).to_string(), count: stack.count(), components: stack.components().map(|components| Tag::Compound(components.as_nbt().clone())) });
    all
}

/// The creative tabs with `c:hidden_from_recipe_viewers`, from the world's data packs and the mods.
pub(crate) fn hidden_tabs(host: &dyn ServerHost) -> Vec<String> {
    let mut tabs = Vec::new();
    add_tag("c:hidden_from_recipe_viewers", &|file| host.resource_stack(PackType::ServerData, file), &mut Vec::new(), &mut tabs);
    tabs
}
/// What a tag of creative tabs holds, with the tags in it. Horizon reads no tags of this kind itself.
fn add_tag(tag: &str, files: &dyn Fn(&Identifier) -> Vec<Vec<u8>>, seen: &mut Vec<String>, out: &mut Vec<String>) {
    let (space, path) = tag.split_once(':').unwrap_or(("minecraft", tag));
    let Ok(file) = Identifier::parse(&format!("{space}:tags/creative_mode_tab/{path}.json")) else { return };
    if seen.iter().any(|seen| seen == tag) {
        return;
    }
    seen.push(tag.to_owned());
    let copies: Vec<serde_json::Value> = files(&file).iter().filter_map(|bytes| serde_json::from_slice(bytes).ok()).collect();
    // A pack that replaces the tag throws away what the packs below it put in.
    let from = copies.iter().rposition(|file| file["replace"] == true).unwrap_or(0);
    for value in copies[from..].iter().filter_map(|file| file["values"].as_array()).flatten() {
        let Some(name) = value.as_str().or_else(|| value["id"].as_str()) else { continue };
        match name.strip_prefix('#') {
            Some(tag) => add_tag(tag, files, seen, out),
            None if out.iter().any(|tab| tab == name) => {}
            None => out.push(if name.contains(':') { name.to_owned() } else { format!("minecraft:{name}") }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::file::pretend::Files;

    const OWN: &str = "world:serverconfig/jei/jei-server.ini";

    fn load(files: &[(&str, &str)]) -> (Permissions, Files) {
        let files = Files::with(files);
        (read(&files, &|_| None).permissions, files)
    }
    #[test]
    fn a_new_world_gets_a_file_of_its_own() {
        let (settings, files) = load(&[]);
        assert_eq!(settings, Permissions { op: true, creative: true, give: false });
        assert!(files.text(OWN).contains("enableCheatModeForGive = false"));
        assert!(files.has("jei/server/world/default/jei-server.ini"));
    }
    #[test]
    fn the_worlds_file_wins_over_the_packs() {
        let pack = "[permissions]\nenableCheatModeForOp = false\nenableCheatModeForGive = true\n";
        let (settings, _) = load(&[("jei/server/world/default/jei-server.ini", pack), (OWN, "[permissions]\nenableCheatModeForOp = true\n")]);
        assert_eq!(settings, Permissions { op: true, creative: true, give: true });
    }
    #[test]
    fn an_older_file_is_taken_over_once() {
        let old = "[\"cheat mode\"]\n\t# words\n\tenableCheatModeForOp = false # no\n\tenableCheatModeForGive = maybe\n[other]\nenableCheatModeForCreative = false\n";
        let (settings, files) = load(&[("world:serverconfig/jei-server.toml", old)]);
        assert_eq!(settings, Permissions { op: false, creative: true, give: false });
        assert!(files.text(OWN).contains("enableCheatModeForOp = false"));
        let (settings, _) = load(&[("world:serverconfig/jei-server.toml", old), (OWN, "")]);
        assert!(settings.op);
    }
    #[test]
    fn who_may_cheat() {
        let may = |op, creative, give, is_creative, level| allowed(&Permissions { op, creative, give }, is_creative, level, || level >= 2);
        assert!(may(true, true, false, true, 0));
        assert!(!may(true, true, false, false, 0));
        assert!(may(true, true, false, false, 2));
        // With operators allowed, `/give` isn't looked at.
        assert!(!may(true, false, true, false, 1));
        assert!(may(false, false, true, false, 2));
        assert!(!may(false, false, false, true, 4));
    }
    #[test]
    fn a_tag_of_tabs_with_tags_in_it() {
        let files = |file: &Identifier| -> Vec<Vec<u8>> {
            let copies: &[&str] = match file.to_string().as_str() {
                "c:tags/creative_mode_tab/hidden.json" => &[
                    r#"{"values": ["lost:tab"]}"#,
                    r##"{"replace": true, "values": ["a:tab", "#c:more"]}"##,
                    r#"{"values": [{"id": "food", "required": false}, "a:tab"]}"#,
                ],
                "c:tags/creative_mode_tab/more.json" => &[r##"{"values": ["b:tab", "#c:hidden"]}"##],
                _ => &[],
            };
            copies.iter().map(|copy| copy.as_bytes().to_vec()).collect()
        };
        let mut tabs = Vec::new();
        add_tag("c:hidden", &files, &mut Vec::new(), &mut tabs);
        assert_eq!(tabs, ["a:tab", "b:tab", "minecraft:food"]);
    }
}
