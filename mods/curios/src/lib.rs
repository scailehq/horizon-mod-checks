//! Curios for Horizon: extra slots to wear rings, belts, necklaces and charms.
//!
//! Another mod makes its item wearable with [`curio::register`], hears of everybody's slots with [`curio::listen`], and
//! finds what somebody wears with [`api`].
use mod_api::{
    AddAttributeTooltipsEvent, AddServerReloadListenersEvent, BlockDropsEvent, ClientHost, Command, ClientPlayerLoggingOutEvent, ClientTickPostEvent,
    ComponentTypesEvent, Config, ConfigKind, ConfigLoadingEvent, ConfigReloadingEvent, DatapackSyncEvent, EnchantedBlockLootEvent, EnchantedEntityLootEvent, EndermanAngerEvent,
    EntityJoinLevelEvent, EntityLeaveLevelEvent, EntityTickListenedEvent, EntityTickPostEvent, EquipmentSlot, Flow, Holder, Hooks, InputKeyEvent, KeyAction, KeyRegistration, ScreenMouseScrolledPreEvent,
    Host, HostSide, ItemTooltipEvent, LeaveReason, LevelHost, LivingDropsEvent, LivingEquipmentChangeEvent, PickupXpEvent,
    PlayerCloneEvent, PlayerLoggedInEvent, PlayerLoggedOutEvent, PlayerRef, PlayerStartTrackingEvent, RegisterCommandsEvent, RegisterConfigsEvent, RegisterEntityLayersEvent, RenderArmEvent, Registrar, RegistrationContext,
    RightClickItemEvent, RunModCommandEvent, ServerAboutToStartEvent, ServerHost, ServerStoppedEvent, ServerTickEvent, ServerTickPhase,
};

use commands::Deed;
use server::Wearer;

pub const ID: &str = "curios";

#[macro_use]
mod say;
pub mod api;
pub mod attributes;
pub mod bag;
pub mod client;
pub mod commands;
pub mod conditions;
pub mod config_file;
pub mod curio;
pub mod drawing;
pub mod events;
pub mod files;
pub mod inventory;
pub mod looks;
pub mod net;
pub mod rules;
pub mod server;
pub mod settings;
pub mod slots;
pub mod tooltip;
pub mod view;

#[derive(Default)]
struct Curios;

fn wearer(host: &dyn Host, entity: u32) -> Option<Wearer> {
    Wearer::of(host, host.entity(entity)?)
}

fn named_slot(name: &str) -> Option<EquipmentSlot> {
    Some(match name {
        "mainhand" => EquipmentSlot::MainHand,
        "offhand" => EquipmentSlot::OffHand,
        "feet" => EquipmentSlot::Feet,
        "legs" => EquipmentSlot::Legs,
        "chest" => EquipmentSlot::Chest,
        "head" => EquipmentSlot::Head,
        "body" => EquipmentSlot::Body,
        "saddle" => EquipmentSlot::Saddle,
        _ => return None,
    })
}

fn online(host: &dyn ServerHost, player: u128) -> Option<PlayerRef> {
    host.players().server_players().into_iter().find(|one| one.uuid() == player)
}

/// The settings and every kind of slot, for a player's own game.
fn gets_kinds(host: &mut dyn ServerHost, player: PlayerRef) {
    net::send_limits(host, player, settings::all().limits);
    net::send_slots(host, player, &slots::on(slots::Side::Server));
}

/// The slots of the files as they are now.
fn gets_slots(host: &mut dyn ServerHost, player: PlayerRef) {
    commands::give(host, player, Deed::Fit);
}

#[mod_api::horizon_mod]
impl Hooks for Curios {
    fn register_configs(&self, _: HostSide, event: &mut RegisterConfigsEvent<'_>) {
        for (kind, text) in [
            (ConfigKind::Client, settings::CLIENT_TEXT),
            (ConfigKind::Common, settings::COMMON_TEXT),
            (ConfigKind::Server, settings::SERVER_TEXT),
        ] {
            event.configs.push(Config::new(ID, kind, text));
        }
    }

    fn register_entity_layers(&self, _: &RegistrationContext, event: &mut RegisterEntityLayersEvent<'_>) {
        drawing::add_layers(event.layers);
    }

    fn render_arm(&self, host: &dyn ClientHost, event: &mut RenderArmEvent<'_>) -> Flow {
        drawing::own_arm(host, event.player_entity_id as u32, event.left, event.draw);
        Flow::Continue
    }

    fn register_commands(&self, _: &mut dyn ServerHost, event: &mut RegisterCommandsEvent<'_>) {
        event.commands.extend(commands::USAGES.map(|usage| Command::op(usage, 2)));
    }

    fn run_mod_command(&self, host: &mut dyn ServerHost, event: &mut RunModCommandEvent<'_>) -> Flow {
        if commands::run(host, event.command) { Flow::Cancel } else { Flow::Continue }
    }

    fn config_loading(&self, host: HostSide, event: &mut ConfigLoadingEvent<'_>) {
        files::loaded(host, event.config);
    }

    fn config_reloading(&self, host: HostSide, event: &mut ConfigReloadingEvent<'_>) {
        files::loaded(host, event.config);
    }

    fn component_types(&self, _: &RegistrationContext, event: &mut ComponentTypesEvent<'_>) {
        event.types.push(attributes::COMPONENT.into());
    }

    fn register(&self, registrar: &mut dyn Registrar, _: &RegistrationContext) {
        net::register(registrar);
        registrar.register_command_argument("slot", commands::SlotArgument);
        registrar.register_key_mapping(
            KeyRegistration::new(view::KEY, "key.keyboard.g").label("key.curios.open.desc").category("key.curios.category"),
        );
        registrar.menu_part(view::MENU, view::Rules);
    }

    fn add_server_reload_listeners(&self, _: &dyn Host, event: &mut AddServerReloadListenersEvent<'_>) {
        files::listen(event.listeners);
    }

    fn server_about_to_start(&self, host: &mut dyn ServerHost, _: &mut ServerAboutToStartEvent) {
        server::forget_all();
        files::use_new(host);
    }

    fn server_stopped(&self, _: &mut dyn ServerHost, _: &mut ServerStoppedEvent) {
        server::forget_all();
    }

    fn server_tick(&self, host: &mut dyn ServerHost, event: &mut ServerTickEvent<'_>) {
        if matches!(event.phase, ServerTickPhase::ServerTickEnd { .. }) {
            files::use_new(host);
            if files::read_again() {
                // `datapack_sync` only asks for the players of this region.
                for player in host.players().server_players() {
                    if Wearer::player(host, player).is_none() && server::worn_by(Holder::Player(player.uuid())).is_some() {
                        gets_kinds(host, player);
                        gets_slots(host, player);
                    }
                }
            }
            if files::to_tell() {
                net::send_limits_to_all(host, settings::all().limits);
            }
        }
    }

    /// A player comes, or the data packs were read again: this is asked for each of them.
    fn datapack_sync(&self, host: &mut dyn ServerHost, event: &mut DatapackSyncEvent<'_>) {
        files::use_new(host);
        // For somebody who's joining it's too early: nothing can be sent or kept yet. `player_logged_in` does it.
        if server::worn_by(Holder::Player(event.player.uuid())).is_some() {
            gets_kinds(host, event.player);
            gets_slots(host, event.player);
        }
    }

    fn player_logged_in(&self, host: &mut dyn ServerHost, event: &mut PlayerLoggedInEvent<'_>) {
        if let Some(player) = online(host, event.player) {
            gets_kinds(host, player);
            gets_slots(host, player);
        }
    }

    fn entity_join_level(&self, host: &mut dyn ServerHost, event: &mut EntityJoinLevelEvent<'_>) -> Flow {
        let has_slots = event.kind == "minecraft:player" || event.loaded_from_disk || slots::on(slots::Side::Server).has_any(event.kind);
        if has_slots && let Some(wearer) = wearer(host, event.entity) {
            server::arrives(host, &wearer);
            if let Some(player) = wearer.player {
                net::send_worn(host, player, &server::everything(&wearer));
            }
        }
        Flow::Continue
    }

    fn entity_leave_level(&self, _: &mut dyn ServerHost, event: &mut EntityLeaveLevelEvent<'_>) {
        if event.reason != LeaveReason::ChangedDimension && event.kind != "minecraft:player" {
            server::forget(Holder::Entity(event.entity));
        }
    }

    fn player_logged_out(&self, _: &mut dyn ServerHost, event: &mut PlayerLoggedOutEvent<'_>) {
        server::forget(Holder::Player(event.player));
        server::gives_nothing(event.player);
        server::leaves(event.player);
        view::left(event.player);
    }

    fn player_clone(&self, host: &mut dyn ServerHost, event: &mut PlayerCloneEvent<'_>) {
        if event.was_death {
            server::gives_nothing(event.player);
        }
        server::cloned(host, event.player);
        server::tell_soon(event.player);
    }

    fn player_start_tracking(&self, host: &mut dyn ServerHost, event: &mut PlayerStartTrackingEvent<'_>) {
        let Some(wearer) = wearer(host, event.entity) else { return };
        if server::worn(&wearer).handlers.is_empty() {
            return;
        }
        if let Some(player) = host.player(event.player) {
            net::send_worn(host, player, &server::everything(&wearer));
        }
    }

    fn entity_tick_listened(&self, _: &mut dyn ServerHost, event: &mut EntityTickListenedEvent) {
        event.listened = true;
    }

    fn entity_tick_post(&self, host: &mut dyn ServerHost, event: &mut EntityTickPostEvent<'_>) {
        server::tick(host, event.entity, event.kind);
    }

    fn living_drops(&self, host: &mut dyn ServerHost, event: &mut LivingDropsEvent<'_>) -> Flow {
        events::drops(host, event);
        Flow::Continue
    }

    fn pickup_xp(&self, host: &mut dyn ServerHost, event: &mut PickupXpEvent<'_>) -> Flow {
        events::experience(host, event);
        Flow::Continue
    }

    fn block_drops(&self, _: &dyn LevelHost, event: &mut BlockDropsEvent<'_>) -> Flow {
        events::block_experience(event);
        Flow::Continue
    }

    fn enchanted_block_loot(&self, _: &dyn LevelHost, event: &mut EnchantedBlockLootEvent<'_>) {
        if let Some(entity) = event.entity.filter(|_| event.enchantment.to_string() == "minecraft:fortune") {
            event.level = event.level.saturating_add_signed(events::fortune(entity.id()));
        }
    }

    fn enchanted_entity_loot(&self, _: &mut dyn ServerHost, event: &mut EnchantedEntityLootEvent<'_>) {
        if let Some(entity) = event.attacker.filter(|_| event.enchantment.to_string() == "minecraft:looting") {
            event.level = event.level.saturating_add_signed(events::looting(entity.id()));
        }
    }

    fn enderman_anger(&self, host: &dyn Host, event: &mut EndermanAngerEvent) -> Flow {
        events::enderman(host, event);
        if event.cancelled { Flow::Cancel } else { Flow::Continue }
    }

    fn right_click_item(&self, host: HostSide, event: &mut RightClickItemEvent<'_>) -> Flow {
        let click = event.click;
        let answer = match host {
            HostSide::Server(host) => host.player(click.player).and_then(|player| events::equip_from_use(host, player, click.hand, click.stack)),
            HostSide::Client(host) => client::would_equip(host, click.player, click.player_entity_id, click.stack),
        };
        let Some(answer) = answer else { return Flow::Continue };
        *event.cancellation_result = answer;
        event.cancelled = true;
        Flow::Cancel
    }

    fn living_equipment_change(&self, host: &mut dyn ServerHost, event: &mut LivingEquipmentChangeEvent<'_>) {
        if let (Some(wearer), Some(slot)) = (wearer(host, event.entity), named_slot(event.slot)) {
            server::armour_changed(host, &wearer, slot, event.from, event.to);
        }
    }

    fn item_tooltip(&self, host: &dyn ClientHost, event: &mut ItemTooltipEvent<'_>) {
        tooltip::slots(host, event.player, event.stack, event.lines);
    }

    fn add_attribute_tooltips(&self, host: &dyn ClientHost, event: &mut AddAttributeTooltipsEvent<'_>) {
        tooltip::bonuses(host, event.player, event.stack, event.advanced, event.lines);
    }

    fn client_tick_post(&self, host: &mut dyn ClientHost, _: &mut ClientTickPostEvent) {
        client::tick(host);
    }

    fn input_key(&self, host: &mut dyn ClientHost, event: &mut InputKeyEvent<'_>) {
        if event.action == KeyAction::Press && host.mod_key(ID, view::KEY).is_some_and(|(on, _)| on == event.key) {
            view::turn(view::Turn::Key);
        }
    }

    fn screen_mouse_scrolled_pre(&self, _: &dyn ClientHost, event: &mut ScreenMouseScrolledPreEvent<'_>) -> Flow {
        if view::shown().is_some() && event.screen.id == "inventory" {
            view::turn(view::Turn::Wheel { mouse: event.screen.mouse, amount: event.scroll[1] });
        }
        Flow::Continue
    }

    fn client_player_logging_out(&self, _: &mut dyn ClientHost, _: &mut ClientPlayerLoggingOutEvent) {
        client::forget_all();
    }
}
