//! Lines for the game's log.
use std::fmt::Arguments;
use std::sync::OnceLock;

/// Something a player may want to know when looking for a cause.
pub fn info(line: Arguments) {
    say!("[JEI/INFO] {line}");
}
/// Something that isn't right, but works.
pub fn warn(line: Arguments) {
    say!("[JEI/WARN] {line}");
}
/// Something that doesn't work.
pub fn error(line: Arguments) {
    say!("[JEI/ERROR] {line}");
}

/// How the game runs something that may fail. A plain `catch_unwind` isn't enough: Horizon hears of the panic first, and writes
/// that the game crashed. Horizon tells no mod how to do better, so JEI's part in the game hands this over.
pub type Contain = fn(&mut dyn FnMut()) -> Result<(), String>;
static CONTAIN: OnceLock<Contain> = OnceLock::new();

pub fn set_contain(contain: Contain) {
    let _ = CONTAIN.set(contain);
}
/// In a test there is no game.
fn plain(run: &mut dyn FnMut()) -> Result<(), String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(run))
        .map_err(|cause| cause.downcast_ref::<String>().cloned().or_else(|| cause.downcast_ref::<&str>().map(|&why| why.into())).unwrap_or("unknown".into()))
}

/// Runs what may be another mod's code. When it fails, JEI goes on: the log says what went wrong.
pub fn guard<T>(what: impl FnOnce() -> String, run: impl FnOnce() -> T) -> Option<T> {
    let (mut run, mut value) = (Some(run), None);
    let done = CONTAIN.get().unwrap_or(&(plain as Contain))(&mut || value = run.take().map(|run| run()));
    if let Err(why) = done {
        error(format_args!("{}: {why}", what()));
    }
    value
}
