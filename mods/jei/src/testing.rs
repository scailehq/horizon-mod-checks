//! A pretend game for the tests of pages: ingredients that are only words, and a player without a world.
use crate::api::*;
use mod_api::{ClientHost, ClientModifiers, prelude::{ClientInputClientHost, ClientOptionsClientHost, ClientTextClientHost, EffectsClientHost, PayloadsClientHost, ScreensClientHost}, CursorShape, DrawContext, GuiDraw, Host, Identifier, Text, TextFormError};
use mod_api::client::widgets::{TextFieldLayout, TextFieldView};
use std::sync::Arc;

pub struct Player;
impl Host for Player {}
mod_api::impl_host_areas!(Player);
impl ClientHost for Player {}
mod_api::impl_client_host_areas!(Player, except(client_text, client_input, client_options, effects, payloads, screens));
thread_local! {
    static CLIPBOARD: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
    static CLOCK: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}
/// Lets the time go on.
pub fn wait(millis: u64) {
    CLOCK.set(CLOCK.get() + millis);
}
pub fn clipboard() -> String {
    CLIPBOARD.with_borrow(String::clone)
}
/// Every key as it is at first.
impl ClientInputClientHost for Player {
    fn mod_key(&self, _: &str, id: &str) -> Option<(String, ClientModifiers)> {
        crate::input::default_of(id).map(|(key, held)| (key.into(), ClientModifiers::new(held)))
    }
    fn key_mapping_matches(&self, _: &str, id: &str, key: &str, held: u32) -> bool {
        crate::input::default_of(id) == Some((key, held & 7))
    }
    fn key_mapping_matches_mouse(&self, owner: &str, id: &str, button: i32, held: u32) -> bool {
        self.key_mapping_matches(owner, id, ["key.mouse.left", "key.mouse.right", "key.mouse.middle"][button as usize], held)
    }
    fn all_keybinds(&self) -> Vec<mod_api::RegisteredKeyBind> {
        Vec::new()
    }
    fn modifiers(&self) -> ClientModifiers {
        ClientModifiers::default()
    }
    fn millis(&self) -> u64 {
        CLOCK.get()
    }
    fn set_clipboard_text(&self, text: &str) -> bool {
        CLIPBOARD.set(text.into());
        true
    }
}
impl ClientOptionsClientHost for Player {
    fn gui_scale(&self) -> Option<u32> {
        Some(2)
    }
    fn gui_options(&self) -> mod_api::ClientGuiOptions {
        mod_api::ClientGuiOptions { gui_scale: 2, attack_indicator: 1, main_hand_left: false, reduced_debug_info: false, advanced_item_tooltips: false, high_contrast: false, show_subtitles: false, notification_display_time: 1.0, text_background_opacity: 0.5, background_for_chat_only: true, menu_blur: 5 }
    }
}
thread_local! {
    static SENT: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    static SERVER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
impl ScreensClientHost for Player {
    fn screen_exclusion(&self) -> Vec<[f32; 4]> {
        Vec::new()
    }
}
impl PayloadsClientHost for Player {
    fn queue_payload_to_server(&self, id: &mod_api::PayloadId, _: mod_api::PayloadBytes) -> Result<mod_api::PayloadAccepted, mod_api::PayloadSendError> {
        SENT.with_borrow_mut(|sent| sent.push(id.0.to_string()));
        Ok(mod_api::PayloadAccepted::Queued)
    }
    fn has_channel(&self, _: &mod_api::PayloadId) -> bool {
        SERVER.get()
    }
}
impl EffectsClientHost for Player {
    fn play_local_sound(&self, _: &mod_api::SoundPlay, _: u32) -> Option<mod_api::SoundRef> {
        None
    }
}

/// What was drawn: the words and the pictures, and where.
pub struct Canvas {
    pub size: [f32; 2],
    moved: [f32; 2],
    clips: usize,
    pub words: Vec<(String, [i32; 2])>,
    pub pictures: Vec<(String, [i32; 4])>,
    pub cursor: Option<CursorShape>,
}
impl Canvas {
    pub fn new(size: [i32; 2]) -> Self {
        Self { size: size.map(|side| side as f32), moved: [0.0; 2], clips: 0, words: vec![], pictures: vec![], cursor: None }
    }
    /// Everything is back where it was.
    pub fn is_tidy(&self) -> bool {
        self.moved == [0.0; 2] && self.clips == 0
    }
    pub fn find(&self, words: &str) -> Option<[i32; 2]> {
        self.words.iter().find(|(one, _)| one == words).map(|(_, at)| *at)
    }
    pub fn count(&self, picture: &str) -> usize {
        self.pictures.iter().filter(|(one, _)| one == picture).count()
    }
}
impl DrawContext for Canvas {
    fn size(&self) -> [f32; 2] {
        self.size
    }
    fn fill(&mut self, _: [f32; 4], _: u32) {}
    fn text_width(&self, text: &str) -> f32 {
        text.chars().count() as f32 * 6.0
    }
    fn gui_paint(&mut self, draws: &[GuiDraw]) -> Result<(), TextFormError> {
        for draw in draws {
            if let GuiDraw::Text { text, x, y, .. } = draw {
                self.words.push((text.plain(), [*x + self.moved[0] as i32, *y + self.moved[1] as i32]));
            }
        }
        Ok(())
    }
    fn gui_nine_slice(&mut self, sprite: &str, [x, y, w, h]: [f32; 4], _: u32) {
        self.pictures.push((sprite.into(), [x + self.moved[0], y + self.moved[1], w, h].map(|at| at as i32)));
    }
    fn sprite(&mut self, _: &str, _: [f32; 4], _: [f32; 4], _: Option<u32>) -> bool {
        true
    }
    fn push_clip(&mut self, _: [f32; 4]) -> Result<(), mod_api::GuiClipRefusal> {
        self.clips += 1;
        Ok(())
    }
    fn pop_clip(&mut self) -> Result<(), mod_api::GuiClipRefusal> {
        self.clips -= 1;
        Ok(())
    }
    fn widget_text_field(&mut self, _: &TextFieldView) -> TextFieldLayout {
        TextFieldLayout::default()
    }
    fn request_cursor(&mut self, shape: CursorShape) {
        self.cursor = Some(shape);
    }
    fn translate(&mut self, by: [f32; 2]) -> bool {
        self.moved = [self.moved[0] + by[0], self.moved[1] + by[1]];
        true
    }
}

/// Texts without a language or a font: a character is 6 wide.
impl ClientTextClientHost for Player {
    fn text_string(&self, text: &Text) -> Result<String, TextFormError> {
        Ok(text.plain())
    }
    fn text_width(&self, text: &Text) -> Result<i32, TextFormError> {
        Ok(text.plain().chars().count() as i32 * 6)
    }
    fn text_split(&self, text: &Text, room: i32) -> Result<Vec<Text>, TextFormError> {
        let mut lines = vec![String::new()];
        for word in text.plain().split(' ') {
            let line = lines.last_mut().unwrap();
            if !line.is_empty() && (line.len() + 1 + word.len()) as i32 * 6 > room {
                lines.push(word.into());
            } else {
                *line = format!("{line} {word}").trim_start().into();
            }
        }
        Ok(lines.iter().map(Text::literal).collect())
    }
}

pub fn words() -> IngredientType {
    IngredientType::new("test")
}
/// An ingredient that is a word. "hidden" is hidden.
pub fn word(word: &'static str) -> TypedIngredient {
    CustomIngredient::new(words(), word).into()
}
pub fn read(ingredient: &TypedIngredient) -> &'static str {
    ingredient.custom::<&'static str>().unwrap()
}

pub struct Words;
impl IngredientHelper for Words {
    fn ingredient_type(&self) -> IngredientType {
        words()
    }
    fn display_name(&self, _: &dyn ClientHost, ingredient: &TypedIngredient) -> String {
        read(ingredient).into()
    }
    fn uid(&self, _: &dyn ClientHost, ingredient: &TypedIngredient, _: UidContext) -> Uid {
        Uid::Other(read(ingredient).into())
    }
    fn identifier(&self, _: &dyn ClientHost, ingredient: &TypedIngredient) -> Identifier {
        Identifier::parse(&format!("test:{}", read(ingredient).replace(" ", "_"))).unwrap()
    }
    fn is_hidden_by_tags(&self, _: &dyn ClientHost, ingredient: &TypedIngredient) -> bool {
        read(ingredient) == "hidden"
    }
    fn to_json(&self, _: &dyn ClientHost, ingredient: &TypedIngredient) -> Option<mod_api::serde_json::Value> {
        Some(read(ingredient).into())
    }
    fn from_json(&self, _: &dyn ClientHost, value: &mod_api::serde_json::Value) -> Option<TypedIngredient> {
        Some(word(value.as_str()?.to_owned().leak()))
    }
}
impl IngredientRenderer for Words {
    fn draw(&self, _: &dyn ClientHost, _: &mut dyn DrawContext, _: &TypedIngredient, _: f32, _: f32, _: RenderContext) {}
    fn tooltip(&self, _: &dyn ClientHost, tooltip: &mut TooltipBuilder, ingredient: &TypedIngredient, _: bool) {
        tooltip.add(mod_api::Text::literal(read(ingredient)));
    }
}

/// JEI with only words in it.
pub fn jei() -> Jei {
    let jei = Jei::new(Arc::default());
    jei.ingredients().register(&Player, vec![], Arc::new(Words), Arc::new(Words), None);
    jei
}

/// The usual settings with a change, for one test at a time: they are the same for the whole game.
pub fn settings(change: impl FnOnce(&mut crate::config::Config)) -> std::sync::MutexGuard<'static, ()> {
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let turn = TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut config = crate::config::Config::default();
    change(&mut config);
    crate::config::put(config);
    turn
}
