//! Lines for the game's log, in place of `eprintln!` and `println!`.
//! Those two stop the whole game when nobody listens any more: a player who closes the launcher's window leaves the game without
//! a place for its messages, and Rust panics at the next one. Here such a line just isn't written, and the game goes on.
//! A mixin's helper file is copied into the game, where this macro doesn't exist. There the same thing is written out in one line.

macro_rules! say {
    ($($text:tt)*) => {{
        use std::io::Write as _;
        let _ = writeln!(std::io::stderr(), $($text)*);
    }};
}
