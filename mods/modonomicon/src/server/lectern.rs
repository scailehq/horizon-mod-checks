//! Books on a lectern, `LecternIntegration`.
use super::{Server, pay};
use crate::item::BOOK_ID;
use crate::network::Told;
use mod_api::{
    BlockClick, BlockEntityRef, BlockUpdateFlags, ClientHost, Compound, EquipmentSlot, GameEventContext, Hand, Host, HostBlockStates,
    InteractionResult, ItemStack, LevelRef, NeighbourUpdate, PlayerRef, ServerHost, SoundSource, Tag,
};

const LECTERN: &str = "minecraft:lectern";

struct Lectern {
    level: LevelRef,
    pos: [i32; 3],
    entity: BlockEntityRef,
    has_book: bool,
}

/// Whether the clicked block is a lectern, and has a book.
fn has_book(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<bool> {
    let state = level.block_state(host, pos)?;
    let lectern = host.block_state_id(LECTERN)?;
    if state.block() != lectern.block() {
        return None;
    }
    state.property(&host.block_states(), "has_book").ok()?.map(|value| value == "true")
}

/// In the player's own game nothing changes yet, but the click ends here when a book of this mod goes on it.
pub fn takes(host: &dyn ClientHost, click: &BlockClick) -> bool {
    host.client_session().client_level().and_then(|level| has_book(host, level, click.pos)) == Some(false)
        && click.stack.is_some_and(|stack| stack.get(&BOOK_ID).is_some())
}

impl Lectern {
    fn at(host: &dyn ServerHost, player: PlayerRef, pos: [i32; 3]) -> Option<Lectern> {
        let level = player.entity().level(host)?;
        let has_book = has_book(host, level, pos)?;
        Some(Lectern { level, pos, entity: host.block_entity(level, pos)?, has_book })
    }

    fn book(&self, host: &dyn ServerHost) -> Option<ItemStack> {
        match self.entity.data(host)?.get(&"Book".into())? {
            Tag::Compound(book) => ItemStack::from_nbt(host, book),
            _ => None,
        }
    }

    /// `setBook`, and after it `LecternBlock.resetBookState`.
    fn set_book(&self, host: &mut dyn ServerHost, player: PlayerRef, book: Option<&ItemStack>) -> bool {
        let mut data = Compound::new();
        if let Some(book) = book {
            let Some(book) = book.to_nbt(host) else { return false };
            data.insert("Book".into(), Tag::Compound(book));
            data.insert("Page".into(), Tag::Int(0));
        }
        if self.entity.replace_data(host, data).is_err() {
            return false;
        }
        let Some(old) = self.level.block_state(host, self.pos) else { return false };
        let states = host.block_states();
        let has_book = if book.is_some() { "true" } else { "false" };
        let new = old.with(&states, "powered", "false").and_then(|state| state.with(&states, "has_book", has_book));
        let Ok(new) = new else { return false };
        let [x, y, z] = self.pos;
        let _ = self.level.set_block(host, self.pos, new, BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS);
        let mut context = GameEventContext::default();
        (context.source_entity, context.affected_state) = (Some(player.entity()), Some(new));
        self.level.game_event(host, "minecraft:block_change", self.middle(), context);
        let _ = self.level.update_neighbors(host, [x, y - 1, z], old, NeighbourUpdate::Neighbours);
        true
    }

    fn middle(&self) -> [f64; 3] {
        self.pos.map(|at| f64::from(at) + 0.5)
    }
}

impl Server {
    /// `LecternIntegration.rightClick`: how the click ends, if it is over with that.
    pub fn lectern(&self, host: &mut dyn ServerHost, click: &BlockClick) -> Option<InteractionResult> {
        let player = host.player(click.player)?;
        let lectern = Lectern::at(host, player, click.pos)?;
        if lectern.has_book {
            let book = lectern.book(host)?;
            let id = book.get(&BOOK_ID)?;
            if !player.entity().is_shift_key_down(host).unwrap_or(false) {
                self.tell(host, player, &Told::OpenBook { book: id });
                return Some(InteractionResult::Success);
            }
            if lectern.set_book(host, player, None)
                && let Some(left) = pay::put_in(host, player, book)
                && !player.has_infinite_materials(host).unwrap_or(false)
            {
                pay::toss(host, player, left);
            }
            if click.stack.is_some() {
                return None;
            }
            // The book may be in this empty hand now. Java goes on with the hand as it was, and then an empty lectern
            // takes the click, unless the other hand holds something. The game here would put the book back.
            let other = if click.hand == Hand::Main { EquipmentSlot::OffHand } else { EquipmentSlot::MainHand };
            let nothing = host.living(player.entity()).is_none_or(|player| player.equipment(host, other).is_none());
            return Some(if nothing { InteractionResult::Success } else { InteractionResult::Pass });
        }
        let held = click.stack.filter(|stack| stack.get(&BOOK_ID).is_some())?;
        let mut one = held.clone();
        if one.set_count(1).is_err() || !lectern.set_book(host, player, Some(&one)) {
            return None;
        }
        if !player.has_infinite_materials(host).unwrap_or(false) {
            pay::hold(host, player, click.hand, held.clone().shrink(1));
        }
        lectern.level.play_sound(host, "minecraft:item.book.put", lectern.middle(), SoundSource::Blocks, 1.0, 1.0);
        Some(InteractionResult::Success)
    }
}
