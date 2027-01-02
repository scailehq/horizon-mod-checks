//! GeOre for Horizon: geodes that grow ores.
//!
//! The blocks, items, recipes and geodes are data, written by tools/geore/generate.py. This is what data can't say: how
//! a budding block grows, the spyglasses, and what the settings change.
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use mod_api::{
    AddPackFindersEvent, BlockKey, BlockPart, BlockPos,
    BlockState, BlockUpdateFlags, CanPerformActionEvent, ClientHost, ClientTickPostEvent,
    Config, ConfigFile, ConfigKind, DataPackFilesEvent, DatapackField, DatapackFieldKind, DatapackValue,
    Direction, FeatureError, Flow, Hooks, Host,
    HostSide, Identifier, InstanceDirectory, InteractionResult, ItemKey, ItemPart,
    LevelWriteHost,
    LivingEntityUseItemFinishEvent, PackRegistration, PackType, PistonPushReactionEvent,
    PlacementModifierContext, PlacementModifierType, PlayerRef, PushReaction, RandomSource,
    RandomTickEvent, RegisterConfigsEvent, Registrar, RegistrationContext,
    ReleaseUsingEvent, ServerAboutToStartEvent, ServerHost, ServerStoppedEvent, SettingChangedEvent, SettingSpec, SoundSource, StatType, Text,
    UseAnimation, UseAnimationV2Event, UseDurationEvent, UseItemEvent,
};

use config_file::{Folder, Shared};
use ores::ORES;
use settings::{Kind, ROWS};

#[macro_use]
mod say;
pub mod config_file;
pub mod growing;
pub mod ores;
pub mod recipes;
pub mod settings;

const ID: &str = "geore";
const NON_MOVABLE: (&str, &str) = (
    "tags/create:block/non_movable",
    r##"{"values": ["#geore:budding_geore"]}"##,
);
/// Ticks one can look through a spyglass.
const LOOKS_FOR: i32 = 1200;
/// Whether the settings were read since the page in Options > Mods last showed them.
static STALE: AtomicBool = AtomicBool::new(false);

/// What a budding block of one ore does.
struct Budding {
    ore: usize,
    /// The small, medium and large bud and the cluster.
    stages: [(String, BlockKey); 4],
}

impl Budding {
    /// The next stage of what is beside the budding block, if it can grow.
    fn next(&self, level: &dyn LevelWriteHost, there: BlockState, side: Direction) -> Option<BlockState> {
        let name = level.state_block(there)?;
        // Of water only a full block will do: level 0 stands still, 8 and up is falling. Horizon tells nothing of the fluid
        // in flowing water, so this looks at the block.
        let level_of = (name == "minecraft:water").then(|| level.state_property(there, "level")).flatten();
        let full = level_of.and_then(|level| level.parse::<u8>().ok()).filter(|level| *level == 0 || *level >= 8);
        let mut wet = level_of.is_some_and(|level| level == "0");
        let stage = if level.block_states().is_air(there)? || full.is_some() {
            0
        } else {
            let stage = self.stages[..3].iter().position(|(stage, _)| stage == name)?;
            if level.state_property(there, "facing")? != side_name(side) {
                return None;
            }
            wet = level.state_property(there, "waterlogged")? == "true";
            stage + 1
        };
        let grown = level.block_state_default(self.stages[stage].1)?;
        let grown = level.state_with_property(grown, "facing", side_name(side))?;
        level.state_with_property(grown, "waterlogged", &wet.to_string())
    }
}

/// A side as block states write it.
fn side_name(side: Direction) -> &'static str {
    match side {
        Direction::Down => "down",
        Direction::Up => "up",
        Direction::North => "north",
        Direction::South => "south",
        Direction::West => "west",
        Direction::East => "east",
    }
}

/// Whether a budding block grows now: one time in five at the usual rate.
fn grows(random: &mut impl RandomSource, rate: f64) -> bool {
    f64::from(random.next_float()) < rate / 5.0
}

#[mod_api::horizon_part]
impl BlockPart for Budding {
    fn random_tick(&self, level: &mut dyn LevelWriteHost, event: &mut RandomTickEvent) -> Flow {
        // The block is made like budding amethyst, which would grow amethyst.
        let Some(mut random) = level.random() else {
            return Flow::Cancel;
        };
        let rate = settings::number(settings::growth(self.ore));
        let side = grows(&mut random, rate).then(|| random.next_int_bound(6));
        let side = side.and_then(|side| Direction::ALL.get(usize::try_from(side.ok()?).ok()?));
        level.set_random(random);
        if let Some(&side) = side {
            let step = side.normal();
            let BlockPos { x, y, z } = event.pos;
            let beside = [x + step[0], y + step[1], z + step[2]];
            let there = level.block_state(beside);
            if let Some(grown) = there.and_then(|there| self.next(level, there, side)) {
                level.set_block(beside, grown, BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS);
            }
        }
        Flow::Cancel
    }

    fn piston_push_reaction(&self, _: &mut PistonPushReactionEvent) -> Option<PushReaction> {
        settings::is_on(settings::STOPS_PISTONS).then_some(PushReaction::Immoveable)
    }
}

/// A spyglass that colours what is seen through it.
struct Spyglass(String);

fn sound(host: &mut dyn ServerHost, player: PlayerRef, sound: &str) {
    let (level, at) = (player.entity().level(host), player.entity().position(host));
    if let (Some(level), Some(at)) = (level, at) {
        level.play_sound(host, sound, at, SoundSource::Players, 1.0, 1.0);
    }
}

#[mod_api::horizon_part]
impl ItemPart for Spyglass {
    fn use_duration(&self, _: &dyn Host, event: &mut UseDurationEvent<'_>) {
        event.duration = LOOKS_FOR;
    }
    fn use_animation_v2(&self, _: &dyn Host, event: &mut UseAnimationV2Event<'_>) {
        *event.animation = UseAnimation::Spyglass;
    }
    fn can_perform_action(&self, _: &dyn Host, event: &mut CanPerformActionEvent<'_>) {
        event.can_perform |= event.ability == "spyglass_scope";
    }
    /// The game starts the use itself, since the item has a use duration.
    fn use_item(&self, host: HostSide, event: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        if let HostSide::Server(host) = host
            && let Some(player) = host.player(event.player)
        {
            sound(host, player, "minecraft:item.spyglass.use");
            player.award_stat(host, StatType::Used, &self.0, 1);
        }
        None
    }
    fn release_using(&self, host: HostSide, event: &mut ReleaseUsingEvent<'_>) {
        stopped(host, event.entity);
    }
}

/// Someone stopped looking through a spyglass.
fn stopped(host: HostSide, mob: Option<i32>) {
    if let HostSide::Server(host) = host
        && mob.is_none()
        && let Some(player) = host.acting_player()
    {
        sound(host, player, "minecraft:item.spyglass.stop_using");
    }
}

/// Lets a geode through one time in so many, more or less often by its setting.
struct Rarity;

impl PlacementModifierType for Rarity {
    fn positions(
        &self,
        context: &mut dyn PlacementModifierContext,
        origin: [i32; 3],
    ) -> Result<Vec<[i32; 3]>, FeatureError> {
        let config = context.config();
        let ore = match config.get("ore") {
            Some(DatapackValue::Text(ore)) => ORES.iter().position(|(name, _)| name == ore),
            _ => None,
        };
        let chance = match config.get("base_chance") {
            Some(DatapackValue::Int(chance)) => *chance as f64,
            _ => 1.0,
        };
        let rate = ore.map_or(1.0, |ore| settings::number(settings::spawns(ore)));
        let kept = context.random().next_double() < rate / chance;
        Ok(if kept { vec![origin] } else { vec![] })
    }
}

fn file_name(file: ConfigKind) -> &'static str {
    match file {
        ConfigKind::Client => "geore-client.toml",
        _ => "geore-common.toml",
    }
}

/// A config was read or read again. Every mod hears of every mod's, so this looks whose it is.
fn loaded(host: HostSide, config: &ConfigFile) {
    if config.mod_id != ID {
        return;
    }
    let (values, checked) = settings::parse(config.kind, &config.text);
    for (setting, value) in values {
        settings::set(setting, value);
    }
    STALE.store(true, Ordering::Relaxed);
    let files = match host {
        HostSide::Server(host) => host.config_files(),
        HostSide::Client(host) => host.config_files(),
    };
    let folder = Shared { mod_id: ID, files };
    config_file::put_right(&folder, ID, file_name(config.kind), &config.text, &checked);
}

/// Puts one value a player picked on the page into its file.
fn picked(files: &dyn mod_api::ConfigFiles, setting: usize, value: f64) {
    settings::set(setting, value);
    let file = match setting {
        settings::INTENSITY => ConfigKind::Client,
        _ => ConfigKind::Common,
    };
    let folder = Shared { mod_id: ID, files };
    let text = folder.read(file_name(file)).and_then(|bytes| String::from_utf8(bytes).ok());
    let text = text.unwrap_or_else(|| settings::default_text(file).to_owned());
    let mut checked = settings::parse(file, &text).1;
    checked.set(&settings::ROWS[setting].path(), settings::ROWS[setting].value(value));
    folder.write(file_name(file), checked.text.as_bytes());
}

fn instance_folder(context: &RegistrationContext) -> Option<PathBuf> {
    match context.instance_dir() {
        #[cfg(unix)]
        Ok(InstanceDirectory::Unix(bytes)) => {
            Some(<std::ffi::OsString as std::os::unix::ffi::OsStringExt>::from_vec(bytes.clone()).into())
        }
        #[cfg(windows)]
        Ok(InstanceDirectory::Windows(units)) => {
            Some(<std::ffi::OsString as std::os::windows::ffi::OsStringExt>::from_wide(units).into())
        }
        _ => None,
    }
}

/// Whether geodes can be moved is settled while the game starts, before it reads the config files.
fn read_early(context: &RegistrationContext) {
    let file = instance_folder(context).map(|folder| folder.join("config/geore-common.toml"));
    if let Some(Ok(text)) = file.map(std::fs::read_to_string) {
        for (setting, value) in settings::parse(ConfigKind::Common, &text).0 {
            settings::set(setting, value);
        }
    }
}

#[derive(Default)]
pub struct GeOre {
    /// The spyglasses, in the order of the ores.
    spyglasses: OnceLock<Vec<ItemKey>>,
}

impl GeOre {
    fn spyglass(&self, item: ItemKey) -> Option<usize> {
        self.spyglasses.get()?.iter().position(|spyglass| *spyglass == item)
    }

    fn register_settings(registrar: &mut dyn Registrar) {
        for row in ROWS.iter() {
            let label = row.label();
            let spec = match row.kind {
                Kind::Switch { default } => SettingSpec::toggle(&row.page, &label, default),
                Kind::Number { default, min, max } => {
                    SettingSpec::range(&row.page, &label, min, max, 0.01, default)
                }
            };
            let heading = format!("{ID}.configuration.{}", row.heading());
            if let Err(error) = registrar.register_setting(spec.tooltip(format!("{label}.tooltip"))) {
                say!("[{ID}] {error}");
            } else if let Err(error) = registrar.categorize_setting(&row.page, &heading) {
                say!("[{ID}] {error}");
            }
        }
    }

    fn register_rarity(registrar: &mut dyn Registrar) {
        let config = vec![
            DatapackField::required("ore", DatapackFieldKind::Text { max_len: 64 }),
            DatapackField::required("base_chance", DatapackFieldKind::Int { min: 1, max: i32::MAX.into() }),
        ];
        registrar.register_placement_modifier_type("configurable_rarity_filter", config, Rarity);
    }
}

#[mod_api::horizon_mod]
impl Hooks for GeOre {
    fn register_configs(&self, _: HostSide, event: &mut RegisterConfigsEvent<'_>) {
        for file in [ConfigKind::Common, ConfigKind::Client] {
            event.configs.push(Config::new(ID, file, settings::default_text(file)));
        }
    }

    fn register(&self, registrar: &mut dyn Registrar, context: &RegistrationContext) {
        read_early(context);
        let mut spyglasses = Vec::new();
        for (ore, (name, _)) in ORES.iter().enumerate() {
            let stages = ["small_{}_bud", "medium_{}_bud", "large_{}_bud", "{}_cluster"].map(|stage| {
                let id = format!("{ID}:{}", stage.replace("{}", name));
                let key = registrar.block_key(&id);
                (id, key)
            });
            let budding = registrar.block_key(&format!("{ID}:budding_{name}"));
            registrar.block_part(budding, Budding { ore, stages });
            let id = format!("{ID}:{name}_spyglass");
            let spyglass = registrar.item_key(&id);
            registrar.item_part(spyglass, Spyglass(id));
            spyglasses.push(spyglass);
        }
        let _ = self.spyglasses.set(spyglasses);
        Self::register_settings(registrar);
        Self::register_rarity(registrar);
    }

    fn server_about_to_start(&self, _: &mut dyn ServerHost, _: &mut ServerAboutToStartEvent) {
        growing::keep();
    }
    fn server_stopped(&self, _: &mut dyn ServerHost, _: &mut ServerStoppedEvent) {
        growing::let_go();
    }

    fn config_loading(&self, host: HostSide, event: &mut mod_api::ConfigLoadingEvent<'_>) {
        loaded(host, event.config);
    }
    fn config_reloading(&self, host: HostSide, event: &mut mod_api::ConfigReloadingEvent<'_>) {
        loaded(host, event.config);
    }

    /// A player changed a setting on the page.
    fn setting_changed(&self, host: &mut dyn ClientHost, event: &mut SettingChangedEvent<'_>) {
        if event.mod_id != ID {
            return;
        }
        let Some(setting) = ROWS.iter().position(|row| row.page == event.key) else {
            return;
        };
        let value = host.setting(ID, event.key).and_then(|value| ROWS[setting].read_page(&value));
        if let Some(value) = value {
            // The slider's sums leave values such as 2.3000000000000003.
            picked(host.config_files(), setting, (value * 1000.0).round() / 1000.0);
        }
    }

    /// The page shows what the files say.
    fn client_tick_post(&self, host: &mut dyn ClientHost, _: &mut ClientTickPostEvent) {
        if !STALE.swap(false, Ordering::Relaxed) {
            return;
        }
        for (setting, row) in ROWS.iter().enumerate() {
            let value = settings::number(setting);
            let shown = host.setting(ID, &row.page).and_then(|value| row.read_page(&value));
            if shown != Some(value) {
                host.set_setting(ID, &row.page, &row.write_page(value));
            }
        }
    }

    fn living_entity_use_item_finish(&self, host: HostSide, event: &mut LivingEntityUseItemFinishEvent<'_>) {
        if self.spyglass(event.stack.item()).is_some() {
            stopped(host, event.entity);
        }
    }

    /// Create's machines may not carry budding blocks off. Horizon lets a mod ship no file in Create's name, so the tag is
    /// handed over here.
    fn data_pack_files(&self, _: &mut dyn ServerHost, event: &mut DataPackFilesEvent<'_>) {
        let (path, text) = NON_MOVABLE;
        event.files.push((path.to_owned(), text.into()));
    }

    fn add_pack_finders(&self, _: HostSide, event: &mut AddPackFindersEvent<'_>) {
        if event.packs.pack_type() != PackType::ServerData || !growing::movable() {
            return;
        }
        let Some(place) = Identifier::parse_namespaced("geore:assets/geore/datapacks/movable_geore") else {
            return;
        };
        let mut title = Text::literal("Movable GeOre Datapack");
        title.style.color = Some("yellow".to_owned());
        let mut pack = PackRegistration::new(place, PackType::ServerData, title);
        pack.always_active = true;
        if let Err(error) = event.packs.add_pack_finders(pack) {
            say!("[{ID}] {error}");
        }
    }
}

/// The colour over the screen while looking through this item, if it is an ore's spyglass.
pub fn spyglass_colour(item: &str) -> Option<u32> {
    let name = item.strip_prefix("geore:")?.strip_suffix("_spyglass")?;
    let ore = ORES.iter().position(|(ore, _)| *ore == name)?;
    Some(tint(ore, settings::number(settings::INTENSITY)))
}

fn tint(ore: usize, intensity: f64) -> u32 {
    let alpha = (intensity as f32 * 255.0).floor() as u32;
    alpha << 24 | ORES[ore].1
}

#[cfg(test)]
mod tests;
