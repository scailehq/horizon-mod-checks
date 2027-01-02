//! Reads the data packs whenever the game does.
use super::names::Names;
use super::{Read, lock};
use crate::ids::own;
use crate::json::Value;
use crate::log;
use crate::shelf::Named;
use mod_api::{
    FileToIdConverter, Host, Identifier, ReloadApply, ReloadResourceError, ServerReloadContext, ServerReloadListener,
    ServerReloadListeners,
};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Books,
    Multiblocks,
    Research,
    Functions,
}

impl Kind {
    const fn folder(self) -> &'static str {
        match self {
            Self::Books => "modonomicon/books",
            Self::Multiblocks => "modonomicon/multiblocks",
            Self::Research => "modonomicon/research",
            Self::Functions => "function",
        }
    }
}

struct Files(Kind, Arc<Read>, Arc<Names>);

type Failed = Box<dyn std::error::Error>;

pub fn listen(listeners: &mut dyn ServerReloadListeners, read: &Arc<Read>, host: &dyn Host) -> Result<(), Failed> {
    let all = [
        ("book_data_manager", ".json", Kind::Books),
        ("multiblock_data_manager", ".json", Kind::Multiblocks),
        ("research_data_manager", ".json", Kind::Research),
        ("functions", ".mcfunction", Kind::Functions),
    ];
    let names = Arc::new(Names::new(host));
    for (name, ending, kind) in all {
        let files = FileToIdConverter::new(kind.folder(), ending)?;
        listeners.add_listener(Identifier::parse(&own(name))?, files, Arc::new(Files(kind, read.clone(), names.clone())))?;
    }
    Ok(())
}

/// What the original can't go on with either: then the game keeps everything it had before.
fn stop(id: &Identifier, why: String) -> ReloadResourceError {
    ReloadResourceError::new(id.clone(), std::io::Error::other(why))
}

/// Research is lists of things, everything else is one thing in each file.
fn check(kind: Kind, path: &str, json: &Value) -> Result<(), String> {
    if kind != Kind::Research && !json.is_object() {
        return Err(format!("Not a JSON Object: {json}"));
    }
    if kind == Kind::Books && !path.contains('/') {
        return Err("A book's file has to be in a folder with the name of the book".to_owned());
    }
    Ok(())
}

impl ServerReloadListener for Files {
    fn prepare(&self, context: &ServerReloadContext) -> Result<Box<dyn ReloadApply>, ReloadResourceError> {
        let (kind, read) = (self.0, self.1.clone());
        if kind == Kind::Functions {
            let names = context.list().map(ToString::to_string).collect();
            return Ok(<dyn ReloadApply>::new(move || *lock(&read.functions) = names));
        }
        let mut files = Named::new();
        for id in context.list() {
            let Some(bytes) = context.read(id) else { continue };
            let json: Value = match serde_json::from_slice(bytes) {
                Ok(json) => json,
                Err(why) => {
                    let (space, path, folder) = (id.namespace(), id.path(), kind.folder());
                    log::error(&format!("Couldn't parse data file '{id}' from '{space}:{folder}/{path}.json': {why}"));
                    continue;
                }
            };
            check(kind, id.path(), &json).map_err(|why| stop(id, why))?;
            files.push((id.to_string(), json));
        }
        let folder = |name: &str| Identifier::parse(&own(name)).expect("a name of ours");
        match kind {
            Kind::Research => {
                files = crate::research::data::sorted(files);
                self.2.check_research(&files).map_err(|why| stop(&folder("research"), why))?;
            }
            Kind::Multiblocks => self.2.check_structures(&files).map_err(|why| stop(&folder("multiblocks"), why))?,
            _ => {}
        }
        Ok(<dyn ReloadApply>::new(move || {
            let mut raw = lock(&read.raw);
            *match kind {
                Kind::Books => &mut raw.books,
                Kind::Multiblocks => &mut raw.multiblocks,
                _ => &mut raw.research,
            } = files;
            // Let go of first: who makes the books holds `made` and then asks for `raw`, so both at once could wait for ever.
            drop(raw);
            *lock(&read.made) = None;
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The game doesn't start when one of the mod's own files is refused.
    #[test]
    fn the_mods_own_files_are_taken() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/data/modonomicon/modonomicon/research");
        let mut count = 0;
        for graph in ["demo", "generated/demo"] {
            for file in std::fs::read_dir(format!("{folder}/{graph}")).unwrap() {
                let json = serde_json::from_slice(&std::fs::read(file.unwrap().path()).unwrap()).unwrap();
                assert_eq!(check(Kind::Research, "demo/facts", &json), Ok(()));
                count += 1;
            }
        }
        assert_eq!(count, 8);
    }

    #[test]
    fn what_stops_the_original_stops_ours() {
        let (list, thing) = (serde_json::json!([]), serde_json::json!({}));
        assert!(check(Kind::Books, "demo/book", &list).is_err());
        assert!(check(Kind::Multiblocks, "tower", &list).is_err());
        assert!(check(Kind::Books, "book", &thing).is_err());
        assert_eq!(check(Kind::Books, "demo/book", &thing), Ok(()));
        assert_eq!(check(Kind::Multiblocks, "tower", &thing), Ok(()));
    }
}
