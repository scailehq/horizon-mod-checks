//! The two keys: one switches the wand's glow, the other opens the colour picker. Both tell the server what they changed.
use crate::ID;
use crate::picker::{Edit, Picker};
use crate::wand::{self, WHITE};
use mod_api::{
    ClientHost, Flow, Hand, InputKeyEvent, ItemStack, KeyAction, KeyRegistration, PayloadCodec, PayloadId, Registrar,
    ScreenCharTypedPreEvent, ScreenKeyPressedPreEvent, ScreenMouseButtonPressedPreEvent, ScreenMouseButtonReleasedPreEvent,
    ScreenMouseDraggedPreEvent, ScreenRenderPostEvent, ServerHost, Text, ToServer,
};
use std::sync::{Mutex, OnceLock};

const TOGGLE: &str = "toggle_glowing";
const OPEN: &str = "open_color_picker";
const SHIFT: u32 = 1;
const ALT: u32 = 4;
/// Control, or the command key on a Mac.
const CONTROL: u32 = if cfg!(target_os = "macos") { 8 } else { 2 };

/// `luminax:toggle_glowing`.
#[derive(PayloadCodec)]
struct Glow {
    enabled: bool,
}

/// `luminax:set_color`.
#[derive(PayloadCodec)]
struct Paint {
    color: i32,
}

/// What the player changed on their wand and the server hasn't sent back yet. The original changes the wand on the screen
/// right away; Horizon only lets the server do that.
struct Ahead {
    /// The wand as the server last sent it.
    seen: ItemStack,
    hand: Hand,
    slot: Option<u8>,
    /// The same wand with the changes.
    wand: ItemStack,
}

#[derive(Default)]
pub struct Keys {
    glow: OnceLock<ToServer<Glow>>,
    paint: OnceLock<ToServer<Paint>>,
    ahead: Mutex<Option<Ahead>>,
    picker: Mutex<Option<Picker>>,
    /// Escape was pressed: hooks about a screen can't close it themselves.
    closes: Mutex<bool>,
}

impl Keys {
    pub fn register(&self, registrar: &mut dyn Registrar) {
        // Java lists them by their names.
        for (id, key) in [(OPEN, "key.keyboard.v"), (TOGGLE, "key.keyboard.x")] {
            registrar.register_key_mapping(
                KeyRegistration::new(id, key).label(&format!("key.luminax.{id}")).category("key.category.luminax.default"),
            );
        }
        let mut payloads = registrar.payload_handlers();
        let mut view = payloads.registrar("1");
        let _ = self.glow.set(view.play_to_server_typed::<Glow>(PayloadId(format!("{ID}:toggle_glowing")), |glow, cx| {
            let player = cx.player().map_err(|e| format!("{e:?}"))?.uuid();
            set_glow(cx.server_host().map_err(|e| format!("{e:?}"))?, player, glow.enabled);
            Ok(())
        }));
        let _ = self.paint.set(view.play_to_server_typed::<Paint>(PayloadId(format!("{ID}:set_color")), |paint, cx| {
            let player = cx.player().map_err(|e| format!("{e:?}"))?.uuid();
            let host = cx.server_host().map_err(|e| format!("{e:?}"))?;
            wand::change(host, player, |wand| wand::set_colour(wand, paint.color));
            Ok(())
        }));
    }

    /// The wand in the player's hands, with what they changed.
    fn wand(&self, host: &dyn ClientHost) -> Option<Ahead> {
        let (hand, seen) = wand::find(|hand| host.local_held_stack(hand))?;
        let slot = host.local_selected_slot();
        let mut ahead = self.ahead.lock().unwrap();
        if let Some(was) = ahead.as_ref()
            && was.hand == hand
            && was.slot == slot
            && was.seen == seen
        {
            return Some(Ahead { wand: was.wand.clone(), seen, hand, slot });
        }
        *ahead = None;
        Some(Ahead { wand: seen.clone(), seen, hand, slot })
    }

    fn remember(&self, wand: Ahead) {
        *self.ahead.lock().unwrap() = Some(wand);
    }

    /// `InputEvent.Key`, after the game and its screens had the key.
    pub fn key(&self, host: &mut dyn ClientHost, event: &InputKeyEvent<'_>) {
        if host.mod_screen() == Some(ID) {
            if event.action != KeyAction::Release {
                self.edit(host, event);
            }
            return;
        }
        if event.action != KeyAction::Press || !host.playing() {
            return;
        }
        if is_on(host, TOGGLE, event.key) {
            self.toggle(host);
        }
        if is_on(host, OPEN, event.key) {
            self.open(host);
        }
    }

    fn toggle(&self, host: &mut dyn ClientHost) {
        let Some(mut held) = self.wand(host) else {
            return;
        };
        let enabled = !wand::glow_of(&held.wand).unwrap_or(false);
        wand::set_glow(&mut held.wand, enabled);
        self.remember(held);
        if let Some(send) = self.glow.get() {
            let _ = send.send(host, &Glow { enabled });
        }
    }

    fn open(&self, host: &mut dyn ClientHost) {
        let Some(held) = self.wand(host) else {
            return;
        };
        let colour = wand::colour_of(&held.wand).unwrap_or(WHITE);
        // It learns how big the screen is when it is drawn, before anybody can click.
        *self.picker.lock().unwrap() = Some(Picker::new(colour as u32, [0.0; 2]));
        *self.closes.lock().unwrap() = false;
        host.mod_screen_open(ID);
    }

    /// Select everything, copy, cut and paste, by the letter the keyboard gives.
    fn edit(&self, host: &mut dyn ClientHost, event: &InputKeyEvent<'_>) {
        if event.modifiers & CONTROL == 0 || event.modifiers & (SHIFT | ALT) != 0 {
            return;
        }
        let edit = match event.layout_key.unwrap_or(event.key) {
            "key.keyboard.a" => Edit::All,
            "key.keyboard.c" => Edit::Copy,
            "key.keyboard.x" => Edit::Cut,
            "key.keyboard.v" => Edit::Paste,
            _ => return,
        };
        if let Some(picker) = self.picker.lock().unwrap().as_mut()
            && let Some(copied) = picker.edit(edit, || clipboard(host))
        {
            copy(host, &copied);
        }
    }

    /// Runs `act` on the picker when it is what the player sees.
    fn with(&self, host: &dyn ClientHost, act: impl FnOnce(&mut Picker)) -> Flow {
        if host.mod_screen() != Some(ID) {
            return Flow::Continue;
        }
        if let Some(picker) = self.picker.lock().unwrap().as_mut() {
            act(picker);
        }
        Flow::Cancel
    }

    pub fn press(&self, host: &dyn ClientHost, event: &ScreenMouseButtonPressedPreEvent<'_>) -> Flow {
        let shift = event.modifiers & SHIFT != 0;
        self.with(host, |picker| picker.press(event.button, event.screen.mouse, shift, host.millis(), &width(host)))
    }

    pub fn drag(&self, host: &dyn ClientHost, event: &ScreenMouseDraggedPreEvent<'_>) -> Flow {
        self.with(host, |picker| picker.drag(event.button, event.screen.mouse, &width(host)))
    }

    pub fn release(&self, host: &dyn ClientHost, event: &ScreenMouseButtonReleasedPreEvent<'_>) -> Flow {
        self.with(host, |picker| picker.release(event.button, event.screen.mouse, &width(host)))
    }

    pub fn screen_key(&self, host: &dyn ClientHost, event: &ScreenKeyPressedPreEvent<'_>) -> Flow {
        self.with(host, |picker| {
            if picker.key(event.key, event.modifiers & SHIFT != 0) {
                *self.closes.lock().unwrap() = true;
            }
        })
    }

    pub fn character(&self, host: &dyn ClientHost, event: &ScreenCharTypedPreEvent<'_>) -> Flow {
        self.with(host, |picker| picker.character(event.c))
    }

    pub fn draw(&self, host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
        let _ = self.with(host, |picker| picker.draw(event.draw, &width(host)));
    }

    /// Before every frame: sends what was picked, and closes the picker when that was asked.
    pub fn frame(&self, host: &mut dyn ClientHost) {
        let picked = self.picker.lock().unwrap().as_mut().map(Picker::take_picked).unwrap_or_default();
        for rgb in picked {
            let color = rgb as i32;
            if let Some(mut held) = self.wand(host) {
                wand::set_colour(&mut held.wand, color);
                self.remember(held);
            }
            if let Some(send) = self.paint.get() {
                let _ = send.send(host, &Paint { color });
            }
        }
        if std::mem::take(&mut *self.closes.lock().unwrap()) {
            host.mod_screen_close(ID);
        }
        if host.mod_screen() != Some(ID) {
            *self.picker.lock().unwrap() = None;
        }
    }

    pub fn tick(&self, host: &mut dyn ClientHost) {
        // The server sent the wand back, or the player holds something else: from now on that counts.
        if self.ahead.lock().unwrap().is_some() {
            let _ = self.wand(host);
        }
        if host.mod_screen() == Some(ID)
            && let Some(picker) = self.picker.lock().unwrap().as_mut()
        {
            picker.tick();
        }
    }
}

/// `KeyMapping.matches`: whether `id` is on this key, whatever else is held, such as the key to sneak.
fn is_on(host: &dyn ClientHost, id: &str, key: &str) -> bool {
    host.mod_key(ID, id).is_some_and(|(on, _)| on == key)
}

/// `Font.width`.
fn width(host: &dyn ClientHost) -> impl Fn(&str) -> i32 {
    move |text| host.text_width(&Text::literal(text)).unwrap_or(0)
}

/// Horizon also checks the mod as WebAssembly, which has no clipboard. It is never built as that.
#[cfg(not(target_arch = "wasm32"))]
fn clipboard(host: &dyn ClientHost) -> String {
    host.clipboard_text().unwrap_or_default()
}

#[cfg(not(target_arch = "wasm32"))]
fn copy(host: &dyn ClientHost, text: &str) {
    host.set_clipboard_text(text);
}

#[cfg(target_arch = "wasm32")]
fn clipboard(_: &dyn ClientHost) -> String {
    String::new()
}

#[cfg(target_arch = "wasm32")]
fn copy(_: &dyn ClientHost, _: &str) {}

/// `ToggleGlowing.handle`: the wand glows or not, and the player reads it above their hotbar.
fn set_glow(host: &mut dyn ServerHost, player: u128, enabled: bool) {
    if !wand::change(host, player, |wand| wand::set_glow(wand, enabled)) {
        return;
    }
    let line = Text::literal("")
        .append(wand::coloured(Text::translate("property.luminax.glowing", vec![]), "gray"))
        .append(Text::literal(": "))
        .append(wand::on_or_off(enabled));
    if let Some(player) = host.player(player) {
        let _ = player.action_bar(host, line);
    }
}

#[cfg(test)]
#[path = "keys_tests.rs"]
mod tests;
