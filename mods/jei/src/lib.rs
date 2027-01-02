//! Just Enough Items, rebuilt for Horizon. Other mods start at [`api`].
#[macro_use]
mod say;
pub mod api;
mod chat;
mod color;
mod config;
mod ingredients;
mod input;
mod jei;
mod life;
pub mod link;
mod list;
mod load;
mod gui;
pub mod log;
mod mod_names;
mod overlay;
pub mod net;
mod pages;
mod places;
mod recipes;
mod screens;
mod server;
mod snbt;
#[cfg(test)]
mod testing;
mod text;
pub mod transfer;
mod ui;
mod vanilla;
mod window;

use mod_api::*;

/// The recipes that JEI asks a server for: `PlatformRecipeHelper`.
const RECIPES: [&str; 7] = ["crafting", "stonecutting", "smelting", "smoking", "blasting", "campfire_cooking", "smithing"];

#[derive(Default)]
struct JustEnoughItems;

/// `mine`: JEI wants this for itself, and the game and other mods don't get it.
macro_rules! take {
    ($event:ident, $mine:expr) => {{
        $event.cancelled = $event.cancelled || $mine;
        if $event.cancelled { Flow::Cancel } else { Flow::Continue }
    }};
}

#[mod_api::horizon_mod]
impl Hooks for JustEnoughItems {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        net::register(r);
        input::register(r);
    }

    // The server.

    fn server_started(&self, host: &mut dyn ServerHost, _: &mut ServerStartedEvent) {
        server::load(host);
    }
    fn server_tick(&self, host: &mut dyn ServerHost, _: &mut ServerTickEvent<'_>) {
        net::tick(host);
    }
    fn level_tick_post(&self, host: HostSide<'_>, event: &mut LevelTickPostEvent) {
        if let HostSide::Server(host) = host {
            net::level_tick(host, event.level);
        }
    }
    fn datapack_sync(&self, host: &mut dyn ServerHost, event: &mut DatapackSyncEvent<'_>) {
        net::tell_hidden_tabs(host, event.player);
        event.recipe_types.extend(RECIPES.map(|kind| format!("minecraft:{kind}")));
    }

    // When JEI starts and stops.

    fn client_player_logging_in(&self, host: &mut dyn ClientHost, _: &mut ClientPlayerLoggingInEvent) {
        life::logged_in(host);
    }
    fn recipes_received(&self, host: &mut dyn ClientHost, event: &mut RecipesReceivedEvent<'_>) {
        life::recipes(host, !event.recipe_types.is_empty());
    }
    fn client_player_logging_out(&self, host: &mut dyn ClientHost, _: &mut ClientPlayerLoggingOutEvent) {
        life::logged_out(host);
    }
    fn client_stopping(&self, host: &mut dyn ClientHost, _: &mut ClientStoppingEvent) {
        life::logged_out(host);
    }
    fn client_resources_reloaded(&self, host: &mut dyn ClientHost, _: &mut ClientResourcesReloadedEvent) {
        life::resources_reloaded(host);
    }
    fn client_tick_post(&self, host: &mut dyn ClientHost, _: &mut ClientTickPostEvent) {
        life::tick(host);
    }

    // Screens.

    fn screen_init_post(&self, host: &dyn ClientHost, event: &mut ScreenInitPostEvent<'_>) {
        life::screen(host, event.screen);
    }
    fn screen_closing(&self, host: &dyn ClientHost, _: &mut ScreenClosingEvent<'_>) {
        life::screen_closed(host);
    }
    fn screen_render_pre(&self, host: &dyn ClientHost, event: &mut ScreenRenderPreEvent<'_>) -> Flow {
        take!(event, life::before_frame(host, event.screen))
    }
    fn screen_render_background(&self, host: &dyn ClientHost, event: &mut ScreenRenderBackgroundEvent<'_>) {
        life::background(host, event.draw);
    }
    fn screen_render_foreground(&self, host: &dyn ClientHost, event: &mut ScreenRenderForegroundEvent<'_>) {
        life::foreground(host, event.draw, event.screen);
    }
    fn screen_render_post(&self, host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
        life::after_frame(host, event.draw, event.screen);
    }
    fn render_tooltip_pre(&self, host: &dyn ClientHost, event: &mut RenderTooltipPreEvent<'_>) -> Flow {
        take!(event, life::hides_tooltip(host))
    }
    fn screen_render_inventory_mob_effects(&self, host: &dyn ClientHost, event: &mut ScreenRenderInventoryMobEffectsEvent<'_>) -> Flow {
        if !event.compact && life::makes_effects_small(host, &places::wide_effects(host, event.screen, event.available_space)) {
            event.compact = true;
        }
        Flow::Continue
    }

    // Keys and the mouse.

    fn screen_key_pressed_pre(&self, host: &dyn ClientHost, event: &mut ScreenKeyPressedPreEvent<'_>) -> Flow {
        take!(event, life::key(host, event.screen, event.key, event.modifiers, false))
    }
    fn screen_key_pressed_post(&self, host: &dyn ClientHost, event: &mut ScreenKeyPressedPostEvent<'_>) -> Flow {
        take!(event, life::key(host, event.screen, event.key, event.modifiers, true))
    }
    fn screen_key_released_pre(&self, _: &dyn ClientHost, event: &mut ScreenKeyReleasedPreEvent<'_>) -> Flow {
        life::key_released(event.key);
        Flow::Continue
    }
    fn screen_char_typed_pre(&self, host: &dyn ClientHost, event: &mut ScreenCharTypedPreEvent<'_>) -> Flow {
        take!(event, life::typed(host, event.c))
    }
    fn screen_preedit_pre(&self, host: &dyn ClientHost, event: &mut ScreenPreeditPreEvent<'_>) -> Flow {
        take!(event, life::is_typing(host))
    }
    fn screen_mouse_button_pressed_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseButtonPressedPreEvent<'_>) -> Flow {
        take!(event, life::mouse_pressed(host, event.screen, event.button, event.modifiers))
    }
    fn screen_mouse_button_released_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseButtonReleasedPreEvent<'_>) -> Flow {
        take!(event, life::mouse_released(host, event.screen, event.button, event.modifiers))
    }
    fn screen_mouse_dragged_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseDraggedPreEvent<'_>) -> Flow {
        take!(event, life::mouse_dragged(host, event.screen, event.button, event.delta, event.modifiers))
    }
    fn screen_mouse_scrolled_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseScrolledPreEvent<'_>) -> Flow {
        take!(event, life::mouse_scrolled(host, event.screen, event.scroll, event.modifiers))
    }

    // The chat.

    fn client_chat_received(&self, host: &mut dyn ClientHost, event: &mut ClientChatReceivedEvent<'_>) -> Flow {
        if let Some(words) = life::said(host, event.message) {
            *event.message = words;
        }
        Flow::Continue
    }
    fn register_client_commands(&self, _: &mut dyn ClientHost, event: &mut RegisterClientCommandsEvent<'_>) {
        event.commands.push(Command::new(&format!("{} <link:text>", chat::COMMAND)));
        event.commands.push(Command::new(life::FOLDER));
    }
    fn command(&self, host: &mut dyn ClientHost, event: &mut CommandEvent<'_>) -> Flow {
        take!(event, life::command(host, event.command))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn horizon_can_load_it() {
        assert_eq!(mod_api::__private::client_requirement("jei"), None);
    }
}
