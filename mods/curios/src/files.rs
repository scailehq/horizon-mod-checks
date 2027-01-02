//! Where the settings and the kinds of slots come from: the settings files, and the data packs' folder `curios`.
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use mod_api::{
    ConfigFile, ConfigKind, FileToIdConverter, Host, HostSide, Identifier, ReloadApply, ReloadResourceError, ServerHost,
    ServerReloadContext, ServerReloadListener, ServerReloadListeners, serde_json,
};

use crate::config_file::{self, Folder, Shared};
use crate::conditions;
use crate::slots::{self, Kinds, Side, Slots, Trouble};
use crate::{ID, settings};

type Files = Vec<(Identifier, serde_json::Value)>;

/// The folder of the world being played, told by the mixin `which_world` when its settings load.
static WORLD: Mutex<Option<PathBuf>> = Mutex::new(None);
/// The data packs' files as they were last read.
static FILES: Mutex<Files> = Mutex::new(Vec::new());
/// Whether those still have to be used.
static NEW: AtomicBool = AtomicBool::new(false);
/// The same, for players that another region holds.
static READ: AtomicBool = AtomicBool::new(false);
/// Whether the players still have to hear of another setting for the window.
static UNTOLD: AtomicBool = AtomicBool::new(false);

pub fn world_opens(folder: &Path) {
    *WORLD.lock().unwrap_or_else(|broken| broken.into_inner()) = Some(folder.to_owned());
}

fn name(kind: ConfigKind) -> String {
    let kind = match kind {
        ConfigKind::Client => "client",
        ConfigKind::Server => "server",
        _ => "common",
    };
    format!("{ID}-{kind}.toml")
}

/// The folder with the world's own copy of the server's settings, when it has one. Horizon reads it for a mod, but has no
/// way to write it.
fn own_copy(name: &str) -> Option<PathBuf> {
    let world = WORLD.lock().unwrap_or_else(|broken| broken.into_inner()).clone()?;
    let folder = world.join("serverconfig");
    folder.join(name).is_file().then_some(folder)
}

struct OwnFolder<'a>(&'a Path);

impl Folder for OwnFolder<'_> {
    fn read(&self, name: &str) -> Option<Vec<u8>> {
        std::fs::read(self.0.join(name)).ok()
    }
    /// The file is written whole or not at all.
    fn write(&self, name: &str, bytes: &[u8]) {
        let (file, part) = (self.0.join(name), self.0.join(format!("{name}.part")));
        if let Err(error) = std::fs::write(&part, bytes).and_then(|()| std::fs::rename(&part, &file)) {
            say!("[{ID}] couldn't save {}: {error}", file.display());
        }
    }
    fn delete(&self, name: &str) {
        if let Err(error) = std::fs::remove_file(self.0.join(name)) {
            say!("[{ID}] couldn't delete {name}: {error}");
        }
    }
}

/// A settings file was read or read again. Every mod hears of every mod's, so this looks whose it is.
pub fn loaded(host: HostSide, config: &ConfigFile) {
    if config.mod_id != ID {
        return;
    }
    let files = match &host {
        HostSide::Server(host) => host.config_files(),
        HostSide::Client(host) => host.config_files(),
    };
    let checked = settings::load(config.kind, &config.text);
    let name = name(config.kind);
    let own = if config.kind == ConfigKind::Server { own_copy(&name) } else { None };
    let own = own.as_deref().map(OwnFolder);
    let shared = Shared { mod_id: ID, files };
    let folder = own.as_ref().map_or(&shared as &dyn Folder, |own| own);
    config_file::put_right(folder, ID, &name, &config.text, &checked);
    if config.kind == ConfigKind::Server {
        UNTOLD.store(true, Ordering::Relaxed);
    }
}

/// True once after the data packs were read.
pub fn read_again() -> bool {
    READ.load(Ordering::Relaxed) && READ.swap(false, Ordering::AcqRel)
}

/// True once after the server's settings changed.
pub fn to_tell() -> bool {
    UNTOLD.load(Ordering::Relaxed) && UNTOLD.swap(false, Ordering::Relaxed)
}

struct Reader;

impl ServerReloadListener for Reader {
    fn prepare(&self, context: &ServerReloadContext) -> Result<Box<dyn ReloadApply>, ReloadResourceError> {
        let mut files = Files::new();
        for id in context.list() {
            let Some(bytes) = context.read(id) else { continue };
            // `SimpleJsonResourceReloadListener`: one that can't be read is told, and doesn't count.
            match serde_json::from_slice(bytes) {
                Ok(value) => files.extend(short(id).map(|id| (id, value))),
                Err(error) => say!("{ID}: couldn't read {id}: {error}"),
            }
        }
        slots::in_order(&mut files);
        Ok(<dyn ReloadApply>::new(move || {
            *FILES.lock().unwrap_or_else(|broken| broken.into_inner()) = files;
            NEW.store(true, Ordering::Release);
            READ.store(true, Ordering::Release);
        }))
    }
}

/// Without the folder and `.json`.
fn short(id: &Identifier) -> Option<Identifier> {
    let path = id.path();
    let path = path.strip_prefix("curios/").unwrap_or(path);
    Identifier::parse(&format!("{}:{}", id.namespace(), path.strip_suffix(".json").unwrap_or(path))).ok()
}

pub fn listen(listeners: &mut dyn ServerReloadListeners) {
    let id = Identifier::parse("curios:slots").expect("a right name");
    let folder = FileToIdConverter::json(ID).expect("a right folder");
    if let Err(refusal) = listeners.add_listener(id, folder, Arc::new(Reader)) {
        say!("{ID}: the data packs can't be read: {refusal:?}");
    }
}

/// `populateData`, when the data packs were read since the last time. True when it did something.
pub fn use_new(host: &mut dyn ServerHost) -> bool {
    if !NEW.load(Ordering::Acquire) || !NEW.swap(false, Ordering::AcqRel) {
        return false;
    }
    let host: &dyn Host = host;
    let all: Vec<String> = host.entity_type_keys().into_iter().map(|kind| kind.id(host)).collect();
    let in_tag = |kind: &str, tag: &str| host.entity_type_in_tag(kind, tag);
    // Only now: while the packs are being read, nobody can ask the game what it has.
    let counts = |id: &Identifier, value: &serde_json::Value| {
        conditions::hold(&conditions::Running(host), value).unwrap_or_else(|error| {
            say!("{ID}: couldn't read {id}: {error}");
            false
        })
    };
    let mut files = FILES.lock().unwrap_or_else(|broken| broken.into_inner());
    files.retain(|(id, value)| counts(id, value));
    let (slots, troubles) = Slots::read(&files, &settings::all().slots, &Kinds { all: &all, in_tag: &in_tag });
    for trouble in troubles {
        match trouble {
            Trouble::Told(text) | Trouble::Stops(text) => say!("{ID}: {text}"),
        }
    }
    slots::set(Side::Server, slots);
    true
}
