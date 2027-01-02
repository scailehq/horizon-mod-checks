//! What a player sees and hears about something they did, `ScholarshipFeedback`.
use crate::i18n;
use mod_api::{PlayerRef, ServerHost, SoundSource, Text};

/// Everybody near hears it.
fn sound(host: &mut dyn ServerHost, player: PlayerRef, sound: &str, volume: f32, pitch: f32) {
    let entity = player.entity();
    if let (Some(level), Some(at)) = (entity.level(host), entity.position(host)) {
        level.play_sound(host, sound, at, SoundSource::Players, volume, pitch);
    }
}

fn no(host: &mut dyn ServerHost, player: PlayerRef, why: Text) {
    let _ = player.action_bar(host, why);
    sound(host, player, "minecraft:entity.villager.no", 0.4, 1.0);
}

pub fn performed(host: &mut dyn ServerHost, player: PlayerRef) {
    sound(host, player, "minecraft:entity.experience_orb.pickup", 0.3, 1.4);
}

pub fn learned(host: &mut dyn ServerHost, player: PlayerRef) {
    sound(host, player, "minecraft:item.book.page_turn", 0.5, 1.2);
}

/// The costs that can't be paid.
pub fn missing(host: &mut dyn ServerHost, player: PlayerRef, costs: Vec<Text>) {
    if costs.is_empty() {
        return invalid(host, player);
    }
    let mut all = Text::literal("");
    for (at, cost) in costs.into_iter().enumerate() {
        if at > 0 {
            all = all.append(Text::literal(", "));
        }
        all = all.append(cost);
    }
    no(host, player, Text::translate(i18n::FEEDBACK_MISSING, vec![all]));
}

pub fn unavailable(host: &mut dyn ServerHost, player: PlayerRef) {
    no(host, player, Text::translate(i18n::FEEDBACK_UNAVAILABLE, Vec::new()));
}

pub fn invalid(host: &mut dyn ServerHost, player: PlayerRef) {
    no(host, player, Text::translate(i18n::FEEDBACK_INVALID, Vec::new()));
}

/// A line in the chat.
pub fn say(host: &mut dyn ServerHost, player: PlayerRef, key: &str, color: &str) {
    let mut line = Text::translate(key, Vec::new());
    line.style.color = Some(color.to_owned());
    let _ = player.tell(host, line);
}
