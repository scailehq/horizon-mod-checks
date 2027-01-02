//! What goes in the game's log. It is written down first, because not every part of the mod can reach the game.
use crate::ids::ID;
use mod_api::{ConsoleLevel, ServerHost};
use std::sync::Mutex;

static LINES: Mutex<Vec<(ConsoleLevel, String)>> = Mutex::new(Vec::new());

fn add(level: ConsoleLevel, line: &str) {
    LINES.lock().unwrap_or_else(|broken| broken.into_inner()).push((level, line.to_owned()));
}

pub fn info(line: &str) {
    add(ConsoleLevel::Info, line);
}

pub fn warn(line: &str) {
    add(ConsoleLevel::Warn, line);
}

pub fn error(line: &str) {
    add(ConsoleLevel::Error, line);
}

fn take() -> Vec<(ConsoleLevel, String)> {
    std::mem::take(&mut *LINES.lock().unwrap_or_else(|broken| broken.into_inner()))
}

/// Gives the game every line since the last time.
pub fn flush(host: &dyn ServerHost) {
    for (level, line) in take() {
        let _ = host.messages().console_log(ID, level, &line);
    }
}

/// The same in a player's own game, which has no log for mods.
pub fn print() {
    for (_, line) in take() {
        say!("[{ID}] {line}");
    }
}
