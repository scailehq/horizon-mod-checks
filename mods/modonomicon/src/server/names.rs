//! The names of everything in the game, for telling whether a data pack's file is right while the game is still reading:
//! then nothing else can be asked of it.
use crate::{game, ids};
use crate::json::{Result, Value};
use crate::model::Known;
use crate::multiblock::{self, Blocks, Rotation};
use crate::research::data::Data;
use crate::shelf::Named;
use mod_api::{BlockKey, BlockState, Host, HostBlockStates, ItemKey, ItemStack, StateProperty, Text};
use std::collections::HashMap;

pub struct Names {
    items: HashMap<String, ItemKey>,
    blocks: HashMap<String, (BlockState, Vec<StateProperty>)>,
    mods: Vec<String>,
    /// A player's own world is read before the game can say how a block looks.
    knows_blocks: bool,
}

impl Names {
    pub fn new(host: &dyn Host) -> Names {
        let block = |key: BlockKey| {
            let state = host.block_state_default(key)?;
            Some((key.id(host).to_string(), (state, host.block_states().definition(key).unwrap_or_default())))
        };
        let blocks: HashMap<_, _> = host.block_keys().into_iter().filter_map(block).collect();
        Names {
            knows_blocks: !blocks.is_empty(),
            items: host.item_keys().into_iter().map(|key| (key.id(host).to_string(), key)).collect(),
            blocks,
            mods: game::mods(host),
        }
    }

    /// What is wrong with all the research together, if something is. The original doesn't go on with it either.
    pub fn check_research(&self, files: &Named) -> Result<()> {
        Data::read_quietly(files, self).map(|_| ())
    }

    pub fn check_structures(&self, files: &Named) -> Result<()> {
        // Without the blocks every structure would look wrong. A really wrong one still gets its line in the log later.
        if self.knows_blocks { multiblock::load(files, self).map(|_| ()) } else { Ok(()) }
    }
}

impl Known for Names {
    fn stack(&self, value: &Value) -> Result<ItemStack> {
        let id = value.as_str().or_else(|| value.get("id")?.as_str()).ok_or("No key id")?;
        self.plain(id).ok_or_else(|| format!("Unknown item {id}"))
    }

    fn ingredient(&self, value: &Value) -> Result<Vec<ItemStack>> {
        let wrong = || format!("Not an ingredient: {value}");
        match value {
            // What is in a tag is only known later.
            Value::String(id) if id.starts_with('#') => Ok(Vec::new()),
            Value::String(id) => self.plain(id).map(|stack| vec![stack]).ok_or_else(wrong),
            Value::Array(all) => all.iter().map(|one| one.as_str().and_then(|id| self.plain(id)).ok_or_else(wrong)).collect(),
            Value::Object(_) => Ok(Vec::new()),
            _ => Err(wrong()),
        }
    }

    fn text(&self, value: &Value) -> Result<Text> {
        match value {
            Value::String(_) | Value::Object(_) => Ok(Text::default()),
            Value::Array(all) if !all.is_empty() => Ok(Text::default()),
            _ => Err(format!("Not a text: {value}")),
        }
    }

    fn plain(&self, id: &str) -> Option<ItemStack> {
        self.items.get(&ids::parse(id).ok()?).filter(|_| id != "minecraft:air").copied().map(ItemStack::of)
    }

    fn has_mod(&self, id: &str) -> bool {
        self.mods.iter().any(|there| there == id)
    }
}

impl Blocks for Names {
    /// The block as it usually is, when it can be like that.
    fn parse(&self, text: &str) -> Option<BlockState> {
        let (name, rest) = text.split_once('[').unwrap_or((text, "]"));
        let (state, known) = self.blocks.get(&ids::parse(name).ok()?)?;
        let mut wanted = rest.strip_suffix(']')?.split(',').filter(|one| !one.trim().is_empty());
        let fits = wanted.all(|one| {
            let Some((name, value)) = one.split_once('=') else { return false };
            known.iter().any(|known| known.name == name.trim() && known.values.iter().any(|there| there == value.trim()))
        });
        fits.then_some(*state)
    }

    fn default_of(&self, _: BlockKey) -> BlockState {
        self.blocks.values().next().expect("a block that was found before").0
    }

    /// What is in a tag is only known later, and the original goes on without it.
    fn tag(&self, _: &str) -> Option<Vec<BlockKey>> {
        Some(Vec::new())
    }

    fn property(&self, _: BlockState, _: &str) -> Option<String> {
        None
    }

    fn is_air(&self, _: BlockState) -> bool {
        false
    }

    fn is_solid(&self, _: BlockState) -> bool {
        true
    }

    fn rotated(&self, state: BlockState, _: Rotation) -> BlockState {
        state
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::Identifier;
    use mod_api::testing::{FakeHost, with_mods};
    use mod_api::prelude::*;
    use serde_json::json;

    #[test]
    fn wrong_files_stop_the_reload() {
        let mods = [mod_api::ModEntry::new(crate::ID, Box::new(crate::Modonomicon::default()))];
        with_mods(mods.into(), || {
            let mut host = FakeHost::new();
            host.registries.resolve_items(["minecraft:stone"].map(|id| Identifier::parse(id).unwrap())).unwrap();
            let mut names = Names {
                items: [("minecraft:stone".to_owned(), host.item_key(&Identifier::parse("stone").unwrap()).unwrap())].into(),
                blocks: HashMap::new(),
                mods: Vec::new(),
                knows_blocks: true,
            };
            let research = |stack: &str| {
                let node = json!([{"id": "a:n", "stages": [{"id": "a:s", "effects": [{"type": "modonomicon:give_item", "stack": {"id": stack}}]}]}]);
                names.check_research(&vec![("a:b/nodes".to_owned(), node)])
            };
            assert_eq!(research("minecraft:stone"), Ok(()));
            assert!(research("minecraft:stones").unwrap_err().contains("Unknown item"));
            let structure = |names: &Names, mapping: Value| {
                let json = json!({"type": "modonomicon:dense", "pattern": [["0"]], "mapping": mapping});
                names.check_structures(&vec![("a:b".to_owned(), json)])
            };
            assert_eq!(structure(&names, json!({"0": {"type": "modonomicon:any"}})), Ok(()));
            let nowhere = json!({"0": {"type": "modonomicon:block", "block": "a:nowhere"}});
            assert!(structure(&names, nowhere.clone()).is_err());
            // A player's own world opens, although nothing is known of its blocks yet.
            names.knows_blocks = false;
            assert_eq!(structure(&names, nowhere), Ok(()));
        });
    }
}
