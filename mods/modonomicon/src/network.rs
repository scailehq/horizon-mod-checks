//! What the server and a player's own game tell each other, `networking`.
use crate::ids::ID;
use crate::json::Value;
use crate::log;
use crate::marks::from_tag;
use crate::shelf::Parts;
use mod_api::{ClientHost, Host, ItemStack, PayloadCodec, PayloadId, PlayerRef, Registrar, ServerHost, ToClient, ToServer, Text, VarInt};
use std::sync::Mutex;

/// To a player.
#[derive(PayloadCodec, Clone, Debug, PartialEq)]
pub enum Told {
    /// One piece of everything the data packs say about books, research and structures.
    Library { at: VarInt, of: VarInt, bytes: Vec<u8> },
    /// The advancements that research waits for.
    Advancements { all: Vec<Known> },
    /// Whether they may use the commands of a gamemaster.
    May { grant: bool },
    OpenBook { book: String },
    News { all: Vec<Heard> },
    ReloadResources,
}

/// An advancement as a player's game needs it: its title and its picture, both as JSON.
#[derive(PayloadCodec, Clone, Debug, PartialEq)]
pub struct Known {
    pub id: String,
    pub title: String,
    pub icon: String,
}

/// `ResearchToastTrigger`.
#[derive(PayloadCodec, Clone, Debug, PartialEq)]
pub struct Heard {
    pub what: What,
    pub id: String,
    pub now: i32,
}

/// `ToastTriggerType`.
#[derive(PayloadCodec, Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Fact,
    Value,
    Node,
    Stage,
}

/// From a player.
#[derive(PayloadCodec, Clone, Debug, PartialEq)]
pub enum Act {
    AddBookmark { address: String },
    RemoveBookmark { address: String },
    CategoryRead { book: String, category: String },
    EntryRead { book: String, entry: String },
    /// They put the book away that they opened from this hand.
    BookClosed { off_hand: bool },
    ClickCommand { book: String, command: String, entry: Option<String> },
    ReadAll { book: String, hidden_too: bool },
    CompleteStage { node: String },
    GrantFact { fact: String },
    RaiseValue { value: String, to: i32 },
    Perform { node: String, fact: String },
    ResourcesReloaded,
    SaveBook { book: String, open: Option<String>, page: i32 },
    SaveCategory { book: String, category: String, scroll: Pair, zoom: f32, open: Option<String>, page: i32 },
    SaveEntry { book: String, entry: String, page: i32 },
}

#[derive(PayloadCodec, Clone, Copy, Debug, PartialEq)]
pub struct Pair {
    pub x: f32,
    pub y: f32,
}

pub type Hear = Box<dyn Fn(&mut dyn ClientHost, Told) + Send + Sync>;
pub type Do = Box<dyn Fn(&mut dyn ServerHost, PlayerRef, Act) + Send + Sync>;

pub fn register(registrar: &mut dyn Registrar, hear: Hear, act: Do) -> (ToClient<Told>, ToServer<Act>) {
    let mut payloads = registrar.payload_handlers();
    let mut version = payloads.registrar("1.0");
    let to_player = version.play_to_client_typed::<Told>(PayloadId(format!("{ID}:told")), move |told, context| {
        hear(context.client_host().map_err(|why| format!("{why:?}"))?, told);
        Ok(())
    });
    let to_server = version.play_to_server_typed::<Act>(PayloadId(format!("{ID}:act")), move |done, context| {
        let player = context.player().map_err(|why| format!("{why:?}"))?;
        act(context.server_host().map_err(|why| format!("{why:?}"))?, player, done);
        Ok(())
    });
    (to_player, to_server)
}

/// A payload may hold a megabyte. This leaves room for the rest.
const PIECE: usize = 900_000;

/// Everything for a player's game, packed and cut in pieces.
pub fn pieces(parts: &Parts) -> Vec<Told> {
    let packed = miniz_oxide::deflate::compress_to_vec_zlib(parts.to_json().to_string().as_bytes(), 6);
    let of = packed.len().div_ceil(PIECE);
    let piece = |(at, bytes): (usize, &[u8])| Told::Library {
        at: VarInt(at as i32),
        of: VarInt(of as i32),
        bytes: bytes.to_vec(),
    };
    packed.chunks(PIECE).enumerate().map(piece).collect()
}

/// The pieces that came so far.
#[derive(Default)]
pub struct Puzzle(Mutex<Vec<u8>>);

/// The title and picture of an advancement as they are sent.
pub fn titled(title: &Text, icon: &ItemStack, host: &dyn Host) -> Option<[String; 2]> {
    let title = from_tag(&host.text_to_nbt(title).ok()?).to_string();
    Some([title, host.item_to_json(Some(icon)).ok()?])
}

/// More than any pack has: a server can't fill the memory of a player's computer.
const MOST: usize = 256 << 20;

impl Puzzle {
    /// The whole once the last piece is there.
    pub fn add(&self, at: i32, of: i32, bytes: &[u8]) -> Option<Parts> {
        let mut there = self.0.lock().unwrap_or_else(|broken| broken.into_inner());
        if at == 0 {
            there.clear();
        }
        there.extend(bytes);
        if at + 1 < of && there.len() < MOST {
            return None;
        }
        let packed = std::mem::take(&mut *there);
        let whole = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&packed, MOST).ok();
        let parts = whole
            .and_then(|whole| serde_json::from_slice::<Value>(&whole).ok())
            .and_then(Parts::from_json);
        if parts.is_none() {
            log::error("The books that the server sent can't be read.");
        }
        parts
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_books_arrive_whole() {
        // Letters that don't pack well, so that more than one piece is needed.
        let mut seed = 7u64;
        let mut word = || {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            format!("{seed:x}")
        };
        let words: Vec<String> = (0..160_000).map(|_| word()).collect();
        let parts = Parts { research: vec![("a:b/facts".to_owned(), json!(words))], ..Parts::default() };
        let puzzle = Puzzle::default();
        let all = pieces(&parts);
        assert!(all.len() > 1);
        let last = all.len() - 1;
        for (at, piece) in all.into_iter().enumerate() {
            let Told::Library { at: number, of, bytes } = piece else { panic!() };
            let whole = puzzle.add(number.0, of.0, &bytes);
            assert_eq!(whole.is_some(), at == last);
            assert!(at != last || whole.as_ref() == Some(&parts));
        }
    }
}
