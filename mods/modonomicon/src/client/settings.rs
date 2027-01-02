//! `ClientConfig`: what a player can set for themselves, in the original's file `config/modonomicon-client.toml` and on the mod's
//! page in the game.
use crate::ids::ID;
use crate::config_file::{self, Checked, Folder, Shared, Verdict};
use mod_api::{ClientHost, ConfigFile, ConfigFiles, ConfigKind, HostSide, Registrar, SettingSpec};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, PoisonError, RwLock};
use toml_edit::Value;

const FILE: &str = "modonomicon-client.toml";
/// The file as the original writes it the first time.
pub const TEXT: &str = include_str!("client.toml");
const HOLD: &str = "qol.associatedItemsHoldDurationMs";
const LOCALES: &str = "qol.fontFallbackLocales";
const LONGEST: i32 = 10_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub enable_smooth_zoom: bool,
    pub store_last_open_page_when_closing_entry: bool,
    pub show_research_toasts: bool,
    pub font_fallback_locales: Vec<String>,
    pub pause_game_when_open: bool,
    pub show_recipe_lookup_hints: bool,
    pub associated_items_hold_duration_ms: i32,
    pub debug_overlay: bool,
}

impl Default for Settings {
    fn default() -> Settings {
        parse(TEXT).0
    }
}

static NOW: LazyLock<RwLock<Arc<Settings>>> = LazyLock::new(RwLock::default);
/// The page in the game doesn't show yet what the file says.
static STALE: AtomicBool = AtomicBool::new(false);

pub fn now() -> Arc<Settings> {
    NOW.read().unwrap_or_else(PoisonError::into_inner).clone()
}

fn set(settings: Settings) {
    *NOW.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(settings);
}

fn number(value: &Value) -> Option<f64> {
    value.as_float().or_else(|| value.as_integer().map(|whole| whole as f64))
}

/// A switch, also one in quotes. NeoForge takes that for right too, but the original then stops the game (map, D107: ours
/// reads it).
fn switch(value: &Value) -> Option<bool> {
    value.as_bool().or_else(|| {
        let is = |word: &str| value.as_str().is_some_and(|written| written.eq_ignore_ascii_case(word));
        if is("true") { Some(true) } else { is("false").then_some(false) }
    })
}

/// `ModConfigSpec.correct`.
fn judge(path: &str, value: &Value) -> Verdict {
    let right = match path {
        HOLD => {
            return match number(value) {
                None => Verdict::Useless,
                // Any number between the two is right, also 50.7. What isn't a number at all stays, and is wrong each time.
                Some(number) if (0.0..=f64::from(LONGEST)).contains(&number) => Verdict::Right,
                Some(number) if number.is_nan() => Verdict::Instead(value.clone()),
                Some(number) => Verdict::Instead(i64::from(if number < 0.0 { 0 } else { LONGEST }).into()),
            };
        }
        // Whatever stands in the list, and also when nothing does.
        LOCALES => value.is_array(),
        _ => switch(value).is_some(),
    };
    if right { Verdict::Right } else { Verdict::Useless }
}

fn parse(text: &str) -> (Settings, Checked) {
    let checked = config_file::check(TEXT, text, judge);
    let on = |path: &str| checked.get(path).and_then(switch).unwrap_or(false);
    let settings = Settings {
        enable_smooth_zoom: on("qol.enableSmoothZoom"),
        store_last_open_page_when_closing_entry: on("qol.storeLastOpenPageWhenClosingEntry"),
        show_research_toasts: on("qol.showResearchToasts"),
        // The original fails at a book when something that isn't a word stands here. Ours passes over it.
        font_fallback_locales: checked
            .get(LOCALES)
            .and_then(Value::as_array)
            .map(|all| all.iter().filter_map(|locale| locale.as_str().map(str::to_owned)).collect())
            .unwrap_or_default(),
        pause_game_when_open: on("qol.pauseGameWhenOpen"),
        show_recipe_lookup_hints: on("qol.showRecipeLookupHints"),
        // Java cuts off what is behind the point.
        associated_items_hold_duration_ms: checked.get(HOLD).and_then(number).unwrap_or_default() as i32,
        debug_overlay: on("debug.debugOverlay"),
    };
    (settings, checked)
}

/// The file was read, or read again. Every mod hears of every mod's.
pub fn load(host: HostSide<'_>, config: &ConfigFile) {
    if config.mod_id != ID || config.kind != ConfigKind::Client {
        return;
    }
    let (settings, checked) = parse(&config.text);
    set(settings);
    STALE.store(true, Ordering::Relaxed);
    let files = match host {
        HostSide::Server(host) => host.config_files(),
        HostSide::Client(host) => host.config_files(),
    };
    config_file::put_right(&Shared { mod_id: ID, files }, ID, FILE, &config.text, &checked);
}

/// A row of the page: its key there, and the setting in the file.
const ROWS: [(&str, &str); 7] = [
    ("enable_smooth_zoom", "qol.enableSmoothZoom"),
    ("store_last_open_page_when_closing_entry", "qol.storeLastOpenPageWhenClosingEntry"),
    ("show_research_toasts", "qol.showResearchToasts"),
    ("pause_game_when_open", "qol.pauseGameWhenOpen"),
    ("show_recipe_lookup_hints", "qol.showRecipeLookupHints"),
    ("associated_items_hold_duration_ms", HOLD),
    ("debug_overlay", "debug.debugOverlay"),
];

/// The page with settings. The list of languages is only in the file: Horizon's page has no row for words.
pub fn register(registrar: &mut dyn Registrar) {
    let (_, file) = parse(TEXT);
    for (key, path) in ROWS {
        let Some((heading, name)) = path.split_once('.') else { continue };
        let label = format!("{ID}.configuration.{name}");
        let spec = match file.get(path).and_then(switch) {
            Some(on) => SettingSpec::toggle(key, &label, on),
            None => SettingSpec::range(key, &label, 0.0, f64::from(LONGEST), 50.0, 750.0),
        };
        if let Err(error) = registrar.register_setting(spec.tooltip(format!("{label}.tooltip"))) {
            crate::log::warn(&format!("no {key} on the page with settings: {error}"));
        } else if let Err(error) = registrar.categorize_setting(key, &format!("{ID}.configuration.{heading}")) {
            crate::log::warn(&format!("no heading for {key} on the page with settings: {error}"));
        }
    }
}

/// A player changed a row on the page: it goes in the file.
pub fn picked(host: &dyn ClientHost, key: &str) {
    let Some((_, path)) = ROWS.iter().find(|(row, _)| *row == key) else { return };
    let Some(value) = host.setting(ID, key) else { return };
    write(host.config_files(), path, &value);
}

fn write(files: &dyn ConfigFiles, path: &str, value: &str) {
    let folder = Shared { mod_id: ID, files };
    let text = folder.read(FILE).and_then(|bytes| String::from_utf8(bytes).ok());
    if let Some(checked) = changed(text.as_deref().unwrap_or(TEXT), path, value) {
        set(parse(&checked.text).0);
        folder.write(FILE, checked.text.as_bytes());
    }
}

/// The file with one other value, as the page says it.
fn changed(text: &str, path: &str, value: &str) -> Option<Checked> {
    let mut checked = parse(text).1;
    let value: Value = match (path, value) {
        (HOLD, value) => (value.parse::<f64>().ok()?.round() as i64).into(),
        (_, value) => value.parse::<bool>().ok()?.into(),
    };
    checked.set(path, value);
    Some(checked)
}

/// The page shows what the file says.
pub fn show(host: &mut dyn ClientHost) {
    if !STALE.swap(false, Ordering::Relaxed) {
        return;
    }
    let settings = now();
    let shown: [(&str, String); 7] = [
        ("enable_smooth_zoom", settings.enable_smooth_zoom.to_string()),
        ("store_last_open_page_when_closing_entry", settings.store_last_open_page_when_closing_entry.to_string()),
        ("show_research_toasts", settings.show_research_toasts.to_string()),
        ("pause_game_when_open", settings.pause_game_when_open.to_string()),
        ("show_recipe_lookup_hints", settings.show_recipe_lookup_hints.to_string()),
        // As the page writes a number.
        ("associated_items_hold_duration_ms", format!("{:?}", f64::from(settings.associated_items_hold_duration_ms))),
        ("debug_overlay", settings.debug_overlay.to_string()),
    ];
    for (key, value) in shown {
        if host.setting(ID, key).as_deref() != Some(&value) {
            host.set_setting(ID, key, &value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::{ConfigEntry, ConfigFileError, ConfigPath, ConfigStat, Host};

    #[test]
    fn the_default_file_holds_the_originals_defaults() {
        let (settings, checked) = parse(TEXT);
        assert!(checked.right);
        let wanted = Settings {
            enable_smooth_zoom: true,
            store_last_open_page_when_closing_entry: false,
            show_research_toasts: true,
            font_fallback_locales: ["zh_cn", "ja_jp", "ko_kr"].map(str::to_owned).into(),
            pause_game_when_open: true,
            show_recipe_lookup_hints: false,
            associated_items_hold_duration_ms: 750,
            debug_overlay: false,
        };
        assert_eq!(settings, wanted);
        // A file that can't be read is written anew, which has to be the original's.
        assert_eq!(parse("= =").1.text, TEXT);
    }

    /// The game's own rule for what a mod may do while settings load, which it otherwise only applies in a real game: a
    /// refused call skips the whole hook, and the settings with it.
    #[test]
    fn the_settings_file_is_read_while_the_game_starts() {
        use mod_api::__private::{ModPhase, PhaseOwner, contain_phase_refusals};
        let read = |mod_id: &str, text: String| {
            let config = ConfigFile::from(mod_api::__private::built::ConfigFile {
                mod_id: mod_id.to_owned(),
                kind: ConfigKind::Client,
                file: FILE.to_owned(),
                text,
            });
            let refused = contain_phase_refusals(|| load(HostSide::Server(&mut StartingHost), &config));
            assert!(refused.is_ok(), "{refused:?}");
        };
        let _phase = PhaseOwner::scope(ModPhase::Config);
        let other = TEXT.replace("Ms = 750", "Ms = 3");
        read("another_mod", other.clone());
        assert_eq!(now().associated_items_hold_duration_ms, 750);
        read(ID, other);
        assert_eq!(now().associated_items_hold_duration_ms, 3);
        read(ID, TEXT.to_owned());
        assert_eq!(*now(), Settings::default());
    }

    /// Answers the read allowed while settings load. Anything else goes to the game's check.
    struct StartingHost;
    impl Host for StartingHost {}
    mod_api::impl_host_areas!(StartingHost, except(config));
    /// A file that is right is never touched.
    struct NoFiles;
    impl ConfigFiles for NoFiles {
        fn read(&self, _: &ConfigPath) -> Result<Vec<u8>, ConfigFileError> {
            unreachable!()
        }
        fn write(&self, _: &ConfigPath, _: &[u8]) -> Result<(), ConfigFileError> {
            unreachable!()
        }
        fn list(&self, _: &ConfigPath, _: Option<&str>, _: u32) -> Result<Vec<ConfigEntry>, ConfigFileError> {
            unreachable!()
        }
        fn stat(&self, _: &ConfigPath) -> Result<Option<ConfigStat>, ConfigFileError> {
            unreachable!()
        }
        fn delete(&self, _: &ConfigPath) -> Result<(), ConfigFileError> {
            unreachable!()
        }
    }
    impl mod_api::prelude::ConfigHost for StartingHost {
        fn config_files(&self) -> &'static dyn ConfigFiles {
            &NoFiles
        }
        fn setting(&self, _: &str, _: &str) -> Option<String> {
            None
        }
    }
    impl mod_api::ServerHost for StartingHost {}
    mod_api::impl_server_host_areas!(StartingHost);

    #[test]
    fn values_are_corrected_as_neoforge_does() {
        let cases = [("-5", "0", 0), ("20000", "10000", 10_000), ("50.7", "50.7", 50), ("\"50\"", "750", 750)];
        for (bad, good, used) in cases {
            let with = |value: &str| TEXT.replace("Ms = 750", &format!("Ms = {value}"));
            let (settings, checked) = parse(&with(bad));
            assert_eq!((checked.text, settings.associated_items_hold_duration_ms), (with(good), used), "{bad}");
        }
        let locales = |list: &str| parse(&TEXT.replace("[\"zh_cn\", \"ja_jp\", \"ko_kr\"]", list));
        let (settings, checked) = locales("[]");
        assert!(checked.right && settings.font_fallback_locales.is_empty());
        let (settings, checked) = locales("[1, \"de_de\"]");
        assert!(checked.right && settings.font_fallback_locales == ["de_de"]);
        assert_eq!(locales("\"de_de\"").0.font_fallback_locales.len(), 3);
        // The pack owner's rule for all our mods (map, D107).
        let (settings, checked) = parse(&TEXT.replace("debugOverlay = false", "debugOverlay = \"TRUE\""));
        assert!(checked.right && settings.debug_overlay);
    }

    #[test]
    fn what_a_player_picks_goes_in_the_file() {
        let after = |path: &str, value: &str| changed(TEXT, path, value).map(|checked| checked.text);
        assert_eq!(after(HOLD, "1250.0"), Some(TEXT.replace("Ms = 750", "Ms = 1250")));
        assert_eq!(after("debug.debugOverlay", "true"), Some(TEXT.replace("Overlay = false", "Overlay = true")));
        assert_eq!(after(HOLD, "much"), None);
        for (_, path) in ROWS {
            assert!(parse(TEXT).1.get(path).is_some(), "{path}");
        }
    }
}
