//! The settings: `config/curios-common.toml` (more kinds of slots), `config/curios-server.toml` (dying and the window) and
//! `config/curios-client.toml` (the button), the original's files.
use std::sync::{Arc, LazyLock, RwLock};

use mod_api::ConfigKind;
use toml_edit::{Array, Value};

use crate::config_file::{self, Checked, Verdict};

/// The files as the original writes them the first time.
pub const COMMON_TEXT: &str = include_str!("common.toml");
pub const SERVER_TEXT: &str = include_str!("server.toml");
pub const CLIENT_TEXT: &str = include_str!("client.toml");

/// `KeepCurios`: whether what is worn stays when a player dies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Keep {
    On,
    /// As the game rule for the inventory says.
    #[default]
    Default,
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, mod_api::PayloadCodec)]
pub struct Limits {
    pub least_columns: i32,
    pub most_on_a_page: i32,
}

/// `ButtonCorner`, with where the button is then: in the inventory, and in the creative one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Corner {
    #[default]
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Corner {
    pub fn places(self) -> ([i32; 2], [i32; 2]) {
        match self {
            Self::TopLeft => ([26, -75], [73, -62]),
            Self::TopRight => ([61, -75], [95, -62]),
            Self::BottomLeft => ([26, -20], [73, -29]),
            Self::BottomRight => ([61, -20], [95, -29]),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Client {
    /// `renderCurios`. Nothing reads it in the original (PORT.md, B68).
    pub draws: bool,
    pub button: bool,
    pub offset: [i32; 2],
    pub creative_offset: [i32; 2],
    pub corner: Corner,
}

#[derive(Clone, Debug, PartialEq)]
pub struct All {
    /// The lines of `slots`.
    pub slots: Arc<Vec<String>>,
    pub keep: Keep,
    pub limits: Limits,
    pub client: Client,
}

static ALL: LazyLock<RwLock<All>> = LazyLock::new(|| {
    RwLock::new(All {
        slots: Arc::default(),
        keep: Keep::Default,
        limits: limits(&check(ConfigKind::Server, SERVER_TEXT)),
        client: client(&check(ConfigKind::Client, CLIENT_TEXT)),
    })
});
/// What the server a player is on told their game. None when it's their own.
static TOLD: RwLock<Option<Limits>> = RwLock::new(None);

pub fn all() -> All {
    ALL.read().unwrap_or_else(|broken| broken.into_inner()).clone()
}

/// Whether this player's own game shows what is worn at all. Asked for every body in every picture.
pub fn draws() -> bool {
    ALL.read().unwrap_or_else(|broken| broken.into_inner()).client.draws
}

/// The server's limits in a player's own game.
pub fn limits_seen() -> Limits {
    TOLD.read().unwrap_or_else(|broken| broken.into_inner()).unwrap_or_else(|| all().limits)
}

pub fn told(limits: Option<Limits>) {
    *TOLD.write().unwrap_or_else(|broken| broken.into_inner()) = limits;
}

/// Takes what a settings file says, and gives back the file as it should be.
pub fn load(kind: ConfigKind, text: &str) -> Checked {
    let checked = check(kind, text);
    let mut all = ALL.write().unwrap_or_else(|broken| broken.into_inner());
    match kind {
        ConfigKind::Client => all.client = client(&checked),
        ConfigKind::Server => {
            all.keep = checked.get("keepCurios").and_then(keep).unwrap_or_default();
            all.limits = limits(&checked);
        }
        _ => {
            let lines = checked.get("slots").and_then(Value::as_array).into_iter().flatten();
            all.slots = Arc::new(lines.filter_map(Value::as_str).map(str::to_owned).collect());
        }
    }
    checked
}

fn check(kind: ConfigKind, text: &str) -> Checked {
    let default = match kind {
        ConfigKind::Client => CLIENT_TEXT,
        ConfigKind::Server => SERVER_TEXT,
        _ => COMMON_TEXT,
    };
    config_file::check(default, text, judge)
}

fn limits(checked: &Checked) -> Limits {
    Limits { least_columns: whole(checked, "menu.minimumColumns"), most_on_a_page: whole(checked, "menu.maxSlotsPerPage") }
}

fn client(checked: &Checked) -> Client {
    let whole = |name: &str| whole(checked, &format!("client.{name}"));
    Client {
        draws: checked.get("client.renderCurios").and_then(switch).unwrap_or(true),
        button: checked.get("client.enableButton").and_then(switch).unwrap_or(true),
        offset: [whole("buttonXOffset"), whole("buttonYOffset")],
        creative_offset: [whole("creativeButtonXOffset"), whole("creativeButtonYOffset")],
        corner: checked.get("client.buttonCorner").and_then(corner).unwrap_or_default(),
    }
}

fn number(value: &Value) -> Option<f64> {
    value.as_float().or_else(|| value.as_integer().map(|whole| whole as f64))
}

/// Java cuts off what is behind the point.
fn whole(checked: &Checked, path: &str) -> i32 {
    checked.get(path).and_then(number).unwrap_or_default() as i32
}

/// A switch, also one in quotes (map, D107).
fn switch(value: &Value) -> Option<bool> {
    value.as_bool().or_else(|| value.as_str()?.to_ascii_lowercase().parse().ok())
}

fn keep(value: &Value) -> Option<Keep> {
    match value.as_str()?.to_ascii_uppercase().as_str() {
        "ON" => Some(Keep::On),
        "DEFAULT" => Some(Keep::Default),
        "OFF" => Some(Keep::Off),
        _ => None,
    }
}

fn corner(value: &Value) -> Option<Corner> {
    match value.as_str()?.to_ascii_uppercase().as_str() {
        "TOP_LEFT" => Some(Corner::TopLeft),
        "TOP_RIGHT" => Some(Corner::TopRight),
        "BOTTOM_LEFT" => Some(Corner::BottomLeft),
        "BOTTOM_RIGHT" => Some(Corner::BottomRight),
        _ => None,
    }
}

fn judge(path: &str, value: &Value) -> Verdict {
    let right = |right: bool| if right { Verdict::Right } else { Verdict::Useless };
    let (min, max) = match path {
        "slots" => return judge_list(value),
        "keepCurios" => return right(keep(value).is_some()),
        "client.buttonCorner" => return right(corner(value).is_some()),
        "client.renderCurios" | "client.enableButton" => return right(switch(value).is_some()),
        "menu.minimumColumns" => (1, 8),
        "menu.maxSlotsPerPage" => (1, 48),
        _ => (-100, 100),
    };
    match number(value) {
        None => Verdict::Useless,
        Some(number) if (f64::from(min)..=f64::from(max)).contains(&number) => Verdict::Right,
        Some(number) if number.is_nan() => Verdict::Instead(value.clone()),
        Some(number) => Verdict::Instead(i64::from(if number < f64::from(min) { min } else { max }).into()),
    }
}

/// `ListValueSpec`: what isn't text goes out of the list.
fn judge_list(value: &Value) -> Verdict {
    let Some(list) = value.as_array() else { return Verdict::Useless };
    if list.iter().all(Value::is_str) {
        return Verdict::Right;
    }
    let texts: Array = list.iter().filter_map(Value::as_str).collect();
    if texts.is_empty() { Verdict::Useless } else { Verdict::Instead(texts.into()) }
}

#[cfg(test)]
#[path = "settings_tests.rs"]
mod tests;
