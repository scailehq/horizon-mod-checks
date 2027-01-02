//! Modonomicon for Horizon.
#[macro_use]
mod say;
pub mod api;
mod client;
mod config_file;
pub mod engine;
mod game;
mod i18n;
mod ids;
mod item;
mod items;
mod json;
mod log;
mod looks;
mod markdown;
mod marks;
mod model;
pub mod multiblock;
mod network;
mod order;
mod recipes;
mod research;
mod server;
mod shelf;
pub mod spoken;
#[cfg(test)]
mod tests;
mod uri;
mod viewer;
mod wrap;

use mod_api::{
    ScheduledTaskEvent,
    Config, ConfigKind, ConfigLoadingEvent, ConfigReloadingEvent, RegisterConfigsEvent, SettingChangedEvent, AddServerReloadListenersEvent, BlockClick, ClientHost, ClientPlayerLoggingOutEvent, ClientResourcesReloadedEvent, ClientTickPostEvent,
    BuildCreativeModeTabContentsEvent, ComponentTypesEvent, CreativeTabEdit, EditCreativeModeTabContentsEvent, ItemModelPropertyEvent, ItemModelUpdateEvent, KeyRegistration, RegisterItemModelsEvent, DatapackSyncEvent, Flow, GuiLayer, GuiLayerDrawEvent, GuiLayerPlacement, Hand, Hooks, Host, HostSide, InteractionResult,
    ItemCraftedEvent, PlayerAdvancementDoneEvent, PlayerChangedDimensionEvent, PlayerContainerCloseEvent, PlayerContainerOpenEvent,
    PlayerInventoryChangedEvent, PlayerLoggedInEvent, PlayerLoggedOutEvent, PlayerRespawnedEvent, RegisterCommandsEvent, RegisterGuiLayersEvent, Registrar,
    RecipesReceivedEvent, RegistrationContext, RenderFramePreEvent, RenderLevelStage, RenderLevelStageEvent, RenderTooltipGatherComponentsEvent, RightClickBlockEvent, RightClickItemEvent, RunModCommandEvent,
    ScreenCharTypedPreEvent, ScreenKeyPressedPreEvent, ScreenMouseButtonPressedPreEvent, ScreenMouseDraggedPreEvent,
    ScreenMouseScrolledPreEvent, ScreenRenderPostEvent, ScreenRenderPreEvent, ServerHost, ServerStoppedEvent, ServerTickEvent,
};
pub use ids::ID;
pub use item::BOOK;

/// For the mixin `look`.
pub const BOOK_ID: &str = item::COMPONENTS[0];

use client::Client;
use server::Server;
use std::sync::Arc;

/// What is written over the game while a structure shows in the world.
const LAYER: &str = "modonomicon:multiblock_hud";

#[derive(Default)]
pub struct Modonomicon {
    server: Arc<Server>,
    client: Arc<Client>,
}

/// In a world on this computer the game tells of a click only once, as the server. Java tells its client first: there the
/// click ends when it puts a structure somewhere, but the server still uses the block.
impl Modonomicon {
    fn put(&self, host: &dyn ServerHost, click: &BlockClick<'_>) {
        let Some(player) = host.player(click.player).filter(|player| player.is_singleplayer_owner(host)) else { return };
        self.client.puts(click.pos, player.entity().direction(host));
    }

    /// Whether this same click already put a structure somewhere.
    fn has_put(&self, host: &dyn ServerHost, player: u128) -> bool {
        self.client.has_put() && host.player(player).is_some_and(|player| player.is_singleplayer_owner(host))
    }
}

#[mod_api::horizon_mod]
impl Hooks for Modonomicon {
    fn register(&self, registrar: &mut dyn Registrar, _: &RegistrationContext) {
        server::register(registrar, &self.server);
        let (client, server) = (self.client.clone(), self.server.clone());
        let (to_players, to_server) = network::register(
            registrar,
            Box::new(move |host, told| client.hear(host, told)),
            Box::new(move |host, player, act| server.act(host, player, act)),
        );
        let part = item::Part { server: self.server.clone(), client: self.client.clone() };
        let book = registrar.item_key(item::BOOK);
        registrar.item_part(book, part);
        registrar.register_key_mapping(
            KeyRegistration::new(client::assoc::KEY, client::assoc::DEFAULT_KEY)
                .label("key.modonomicon.open_associated_entry")
                .category("key.category.modonomicon.modonomicon"),
        );
        client::settings::register(registrar);
        self.server.connect(to_players);
        self.client.connect(to_server);
        api::runs(&self.server, &self.client);
        viewer::register();
    }

    fn register_configs(&self, _: HostSide<'_>, event: &mut RegisterConfigsEvent<'_>) {
        event.configs.push(Config::new(ID, ConfigKind::Client, client::settings::TEXT));
    }

    fn config_loading(&self, host: HostSide<'_>, event: &mut ConfigLoadingEvent<'_>) {
        client::settings::load(host, event.config);
    }

    fn config_reloading(&self, host: HostSide<'_>, event: &mut ConfigReloadingEvent<'_>) {
        client::settings::load(host, event.config);
    }

    fn setting_changed(&self, host: &mut dyn ClientHost, event: &mut SettingChangedEvent<'_>) {
        if event.mod_id == ID {
            client::settings::picked(host, event.key);
        }
    }

    fn component_types(&self, _: &RegistrationContext, event: &mut ComponentTypesEvent<'_>) {
        event.types.extend(item::COMPONENTS.map(str::to_owned));
    }

    fn register_item_models(&self, _: &RegistrationContext, event: &mut RegisterItemModelsEvent<'_>) {
        event.models.push(item::BOOK.to_owned());
    }

    /// The usual look of a book. The mixin `look` draws one that has its own.
    fn item_model_update(&self, _: &dyn ClientHost, event: &mut ItemModelUpdateEvent<'_>) {
        if event.kind == item::BOOK && event.stack.get(&item::BOOK_ID).and_then(|book| engine::look_of(&book)).is_none() {
            event.models.push("usual".to_owned());
        }
    }

    /// `IsBookOpen`.
    fn item_model_property(&self, _: &dyn ClientHost, event: &mut ItemModelPropertyEvent<'_>) {
        if event.property == "modonomicon:is_book_open" {
            event.value = event.stack.get(&item::BOOK_OPEN) == Some(true);
        }
    }

    // The creative inventory.

    fn build_creative_mode_tab_contents(&self, host: &mut dyn ClientHost, event: &mut BuildCreativeModeTabContentsEvent<'_>) {
        event.items.extend(item::in_tab(&*host, &self.client.shelf(), event.tab));
    }

    /// Horizon lists every item of a mod that is in no tab when a player searches. Java doesn't.
    fn edit_creative_mode_tab_contents(&self, host: &dyn Host, event: &mut EditCreativeModeTabContentsEvent<'_>) {
        if event.tab.to_string() == "minecraft:search" {
            event.edits.extend(item::plain(host).map(|stack| CreativeTabEdit::Remove { stack }));
        }
    }

    // The world.

    fn add_server_reload_listeners(&self, host: &dyn Host, event: &mut AddServerReloadListenersEvent<'_>) {
        self.server.listen(host, event);
    }

    fn datapack_sync(&self, host: &mut dyn ServerHost, event: &mut DatapackSyncEvent<'_>) {
        self.server.sync(host, event);
    }

    fn register_commands(&self, _: &mut dyn ServerHost, event: &mut RegisterCommandsEvent<'_>) {
        event.commands.extend(server::commands::all());
    }

    fn run_mod_command(&self, host: &mut dyn ServerHost, event: &mut RunModCommandEvent<'_>) -> Flow {
        self.server.command(host, event.command)
    }

    fn player_logged_in(&self, host: &mut dyn ServerHost, event: &mut PlayerLoggedInEvent<'_>) {
        self.server.welcome(host, event.player);
        self.server.came(host, event.player, event.name, true);
    }

    fn player_respawned(&self, host: &mut dyn ServerHost, event: &mut PlayerRespawnedEvent<'_>) {
        self.server.came(host, event.player, event.name, true);
    }

    fn player_changed_dimension(&self, host: &mut dyn ServerHost, event: &mut PlayerChangedDimensionEvent<'_>) {
        self.server.came(host, event.player, event.name, false);
    }

    fn player_logged_out(&self, _: &mut dyn ServerHost, event: &mut PlayerLoggedOutEvent<'_>) {
        self.server.left(event.player);
    }

    fn player_inventory_changed(&self, host: &mut dyn ServerHost, event: &mut PlayerInventoryChangedEvent<'_>) {
        self.server.inventory_changed(host, event.player, event.stacks);
    }

    fn player_container_open(&self, host: &mut dyn ServerHost, event: &mut PlayerContainerOpenEvent<'_>) {
        self.server.menu_opened(host, event.player, event.menu);
    }

    fn player_container_close(&self, host: &mut dyn ServerHost, event: &mut PlayerContainerCloseEvent<'_>) {
        self.server.menu_closed(host, event.player, event.menu);
    }

    fn item_crafted(&self, host: &mut dyn ServerHost, event: &mut ItemCraftedEvent<'_>) {
        self.server.crafted(host, event.player, event.stack);
    }

    fn player_advancement_done(&self, host: &mut dyn ServerHost, event: &mut PlayerAdvancementDoneEvent<'_>) {
        self.server.advanced(host, event.player, event.advancement);
    }

    fn scheduled_task(&self, host: &mut dyn ServerHost, event: &mut ScheduledTaskEvent) {
        if event.owner == ids::ID {
            self.server.ordered(host, event.token);
        }
    }

    fn server_stopped(&self, host: &mut dyn ServerHost, _: &mut ServerStoppedEvent) {
        self.server.stopped();
        log::flush(host);
    }

    fn server_tick(&self, host: &mut dyn ServerHost, _: &mut ServerTickEvent<'_>) {
        log::flush(host);
    }

    // A player's own game.

    fn recipes_received(&self, _: &mut dyn ClientHost, _: &mut RecipesReceivedEvent) {
        self.client.recipes_came();
    }

    fn client_resources_reloaded(&self, host: &mut dyn ClientHost, _: &mut ClientResourcesReloadedEvent) {
        self.client.new_files(host);
    }

    fn client_player_logging_out(&self, _: &mut dyn ClientHost, _: &mut ClientPlayerLoggingOutEvent) {
        self.client.leave();
    }

    fn client_tick_post(&self, host: &mut dyn ClientHost, _: &mut ClientTickPostEvent) {
        client::settings::show(host);
        self.client.tick(host);
    }

    fn render_frame_pre(&self, host: &mut dyn ClientHost, event: &mut RenderFramePreEvent) {
        self.client.frame(host, event.partial_tick);
    }

    // JEI comes first with its window over a book, and last with what it says beside the mouse.

    #[listener(priority = -100, receive_cancelled)]
    fn screen_render_pre(&self, host: &dyn ClientHost, event: &mut ScreenRenderPreEvent<'_>) -> Flow {
        self.client.cover(host, event.cancelled);
        Flow::Continue
    }

    #[listener(priority = 100)]
    fn screen_render_post(&self, host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
        self.client.draw(host, event);
    }

    fn register_gui_layers(&self, _: &RegistrationContext, event: &mut RegisterGuiLayersEvent<'_>) {
        event.layers.push(GuiLayer { id: LAYER.into(), placement: GuiLayerPlacement::Below("minecraft:boss_overlay".into()) });
    }

    fn gui_layer_draw(&self, host: &dyn ClientHost, event: &mut GuiLayerDrawEvent<'_>) {
        match event.layer {
            LAYER => self.client.draw_hud(host, &mut *event.draw),
            engine::TOAST => self.client.draw_toast(host, &mut *event.draw),
            _ => {}
        }
    }

    fn render_tooltip_gather_components(&self, host: &dyn ClientHost, event: &mut RenderTooltipGatherComponentsEvent<'_>) -> Flow {
        self.client.gather(host, event);
        Flow::Continue
    }

    fn render_level_stage(&self, host: &dyn ClientHost, event: &mut RenderLevelStageEvent<'_>) {
        if event.stage == RenderLevelStage::AfterTranslucentBlocks {
            self.client.look(host);
        }
    }

    #[listener(priority = -100)]
    fn screen_mouse_button_pressed_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseButtonPressedPreEvent<'_>) -> Flow {
        self.client.press(host, event)
    }

    #[listener(priority = -100)]
    fn screen_mouse_dragged_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseDraggedPreEvent<'_>) -> Flow {
        self.client.drag(host, event)
    }

    #[listener(priority = -100)]
    fn screen_mouse_scrolled_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseScrolledPreEvent<'_>) -> Flow {
        self.client.wheel(host, event)
    }

    #[listener(priority = -100)]
    fn screen_key_pressed_pre(&self, host: &dyn ClientHost, event: &mut ScreenKeyPressedPreEvent<'_>) -> Flow {
        self.client.key(host, event)
    }

    #[listener(priority = -100)]
    fn screen_char_typed_pre(&self, host: &dyn ClientHost, event: &mut ScreenCharTypedPreEvent<'_>) -> Flow {
        self.client.typed(host, event)
    }

    // Both sides.

    fn right_click_item(&self, host: HostSide<'_>, event: &mut RightClickItemEvent<'_>) -> Flow {
        let click = event.click;
        let HostSide::Server(host) = host else { return Flow::Continue };
        if self.has_put(host, click.player) {
            *event.cancellation_result = InteractionResult::Success;
            return Flow::Cancel;
        }
        if !self.server.used(host, click.player, click.stack, click.hand) {
            return Flow::Continue;
        }
        *event.cancellation_result = InteractionResult::Success;
        Flow::Cancel
    }

    fn right_click_block(&self, host: HostSide<'_>, event: &mut RightClickBlockEvent<'_>) -> Flow {
        let click = event.click;
        let done = match host {
            HostSide::Server(host) => {
                if self.has_put(host, click.player) {
                    // The first hand put a structure there, so the click is over, as in Java.
                    if let Some(player) = host.player(click.player).and_then(|player| host.living(player.entity())) {
                        player.swing(host, Hand::Main, true);
                    }
                    *event.cancellation_result = InteractionResult::Consume;
                    return Flow::Cancel;
                }
                self.put(host, click);
                self.server.lectern(host, click)
            }
            HostSide::Client(host) => {
                let direction = client::preview::faces(host);
                let done = self.client.puts(click.pos, direction) || server::lectern::takes(host, click);
                done.then_some(InteractionResult::Success)
            }
        };
        let Some(done) = done else { return Flow::Continue };
        *event.cancellation_result = done;
        Flow::Cancel
    }
}
