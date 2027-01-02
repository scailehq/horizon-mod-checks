//! What a player's own game asks for, `networking`.
use super::{How, Mark, NORMAL, Server, notice, pay};
use crate::i18n;
use crate::json::Value;
use crate::log;
use crate::marks::{Address, MARKS, Marks};
use crate::model::{Book, Command, Entry};
use crate::network::Act;
use crate::research::data::Trigger;
use crate::research::state::State;
use mod_api::{PermissionLevel, PlayerRef, ServerHost};
use std::sync::Arc;

const GAMEMASTERS: u8 = 2;

pub(super) fn is_gamemaster(host: &dyn ServerHost, player: PlayerRef) -> bool {
    player.permission_level(host).is_some_and(|level| level >= GAMEMASTERS)
}

/// More bookmarks than any book has entries: nobody's game can fill the save with them.
const MOST_BOOKMARKS: usize = 10_000;

/// `ResearchActions.Result`.
enum Done {
    Performed,
    Invalid,
    Unavailable,
    Unaffordable,
}

impl Server {
    pub fn act(&self, host: &mut dyn ServerHost, player: PlayerRef, act: Act) {
        let id = player.uuid();
        // On a server the original forgets which page of a list was open.
        let alone = player.is_singleplayer_owner(host);
        match act {
            Act::AddBookmark { address } => {
                let Some((address, book)) = self.address(host, &address) else { return };
                if address.entry.as_ref().is_some_and(|entry| book.entry(entry).is_none()) {
                    return;
                }
                self.with_marks(host, id, |marks| {
                    let all = &mut marks.book(&book.id).bookmarks;
                    if all.len() < MOST_BOOKMARKS && all.iter().all(|there| there.entry != address.entry) {
                        all.push(address);
                    }
                });
            }
            Act::RemoveBookmark { address } => {
                let Some((address, book)) = self.address(host, &address) else { return };
                self.with_marks(host, id, |marks| {
                    let all = &mut marks.book(&book.id).bookmarks;
                    if let Some(at) = all.iter().position(|there| *there == address) {
                        all.remove(at);
                    }
                });
            }
            Act::CategoryRead { book, category } => {
                if self.book(host, &book).is_some_and(|book| book.category(&category).is_some()) {
                    self.with_marks(host, id, |marks| {
                        marks.category(&book, &category).unread = false;
                        marks.book(&book).read_categories.insert(category);
                    });
                }
            }
            Act::EntryRead { book, entry } => {
                self.tell_rights(host, player);
                if let Some((book, entry)) = self.entry(host, &book, &entry) {
                    self.with_marks(host, id, |marks| {
                        marks.entry(&book.id, &entry.category, &entry.id).unread = false;
                        marks.book(&book.id).read_entries.insert(entry.id.clone());
                    });
                    self.viewed(host, player, &entry.id);
                }
            }
            Act::BookClosed { off_hand } => {
                let hand = if off_hand { mod_api::Hand::Off } else { mod_api::Hand::Main };
                let held = host.living(player.entity()).and_then(|living| living.hand_item(host, hand));
                let known = |id: String| self.book(host, &id).is_some();
                if let Some(mut stack) = held.filter(|stack| stack.get(&crate::item::BOOK_ID).is_some_and(known)) {
                    let _ = stack.set(&crate::item::BOOK_OPEN, false);
                    pay::hold(host, player, hand, Some(stack));
                }
            }
            Act::ClickCommand { book, command, entry } => {
                let Some(book) = self.book(host, &book) else { return };
                let Some(command) = book.commands.get(&command) else { return };
                if entry.is_some_and(|entry| command.entries.contains(&entry)) {
                    self.run(host, player, &book.id, command);
                } else {
                    notice::say(host, player, i18n::FAILURE_NOT_ALLOWED_HERE, "red");
                }
            }
            Act::ReadAll { book, hidden_too } => {
                let Some(book) = self.book(host, &book) else { return };
                let made = self.made(host);
                for entry in book.entries_in_order() {
                    let Some(state) = self.state(host, id) else { return };
                    if hidden_too || made.shelf.eyes(&book, &state).sees_entry(entry) {
                        self.viewed(host, player, &entry.id);
                    }
                }
            }
            Act::CompleteStage { node } => {
                let made = self.made(host);
                let data = &made.shelf.research;
                let Some(state) = self.state(host, id) else { return };
                let Some(stage) = state.ready(data, &node) else { return notice::invalid(host, player) };
                let costs = stage.manual.as_deref().unwrap_or_default();
                let Some(reserved) = pay::reserve(host, player, costs) else {
                    let missing = pay::missing(host, player, costs);
                    return notice::missing(host, player, missing);
                };
                self.change(host, player, NORMAL, |change| change.complete_manual(&node, stage));
                pay::pay(host, player, costs, reserved);
            }
            Act::GrantFact { fact } => {
                if is_gamemaster(host, player) && self.made(host).shelf.research.facts.contains_key(&fact) {
                    self.grant(host, player, &fact);
                }
            }
            Act::RaiseValue { value, to } => {
                if is_gamemaster(host, player) && self.made(host).shelf.research.values.contains_key(&value) {
                    self.change(host, player, ALWAYS, |change| {
                        let missing = to.wrapping_sub(change.state.value(&value));
                        if missing > 0 {
                            change.add_value(&value, missing);
                        }
                    });
                }
            }
            Act::Perform { node, fact } => match self.perform(host, player, &node, &fact) {
                Done::Performed => notice::performed(host, player),
                Done::Invalid => notice::invalid(host, player),
                Done::Unavailable => notice::unavailable(host, player),
                Done::Unaffordable => {
                    let made = self.made(host);
                    let costs = made.shelf.research.action(&fact).map_or(&[][..], |action| &action.cost);
                    let missing = pay::missing(host, player, costs);
                    notice::missing(host, player, missing);
                }
            },
            Act::ResourcesReloaded => {
                if !is_gamemaster(host, player) {
                    return;
                }
                if !player.entity().run_command_silent(host, "reload", PermissionLevel::Gamemasters) {
                    notice::say(host, player, "commands.reload.failure", "red");
                }
                notice::say(host, player, i18n::RELOAD_SUCCESS, "green");
            }
            Act::SaveBook { book, open, page } => {
                if let Some(book) = self.book(host, &book)
                    && open.as_ref().is_none_or(|open| book.category(open).is_some())
                {
                    self.with_marks(host, id, |marks| {
                        let mark = marks.book(&book.id);
                        mark.open_category = open;
                        if alone {
                            mark.open_page = page;
                        }
                    });
                }
            }
            Act::SaveCategory { book, category, scroll, zoom, open, page } => {
                let numbers = [scroll.x, scroll.y, zoom];
                if let Some(book) = self.book(host, &book)
                    && book.category(&category).is_some()
                    && open.as_ref().is_none_or(|open| book.entry(open).is_some())
                    // The save can't hold anything else.
                    && numbers.iter().all(|number| number.is_finite())
                {
                    self.with_marks(host, id, |marks| {
                        let mark = marks.category(&book.id, &category);
                        (mark.scroll, mark.zoom, mark.open_entry) = ([scroll.x, scroll.y], zoom, open);
                        if alone {
                            mark.open_page = page;
                        }
                    });
                }
            }
            Act::SaveEntry { book, entry, page } => {
                if let Some((book, entry)) = self.entry(host, &book, &entry) {
                    self.with_marks(host, id, |marks| {
                        marks.entry(&book.id, &entry.category, &entry.id).open_page = page;
                    });
                }
            }
        }
    }

    fn book(&self, host: &dyn ServerHost, id: &str) -> Option<Arc<Book>> {
        self.made(host).shelf.book(id).cloned()
    }

    fn entry(&self, host: &dyn ServerHost, book: &str, entry: &str) -> Option<(Arc<Book>, Arc<Entry>)> {
        let book = self.book(host, book)?;
        let entry = book.entry(entry)?.clone();
        Some((book, entry))
    }

    fn address(&self, host: &dyn ServerHost, json: &str) -> Option<(Address, Arc<Book>)> {
        let address = Address::from_json(&serde_json::from_str::<Value>(json).ok()?).ok()?;
        let book = self.book(host, &address.book)?;
        Some((address, book))
    }

    /// `onEntryViewedOnce`.
    fn viewed(&self, host: &mut dyn ServerHost, player: PlayerRef, entry: &str) {
        self.fire(host, player, |_, hook| matches!(&hook.trigger, Trigger::EntryViewedOnce(id) if id == entry));
    }

    /// `ResearchGrants.grantFact`.
    pub(super) fn grant(&self, host: &mut dyn ServerHost, player: PlayerRef, fact: &str) {
        self.change(host, player, ALWAYS, |change| {
            change.grant_fact(fact);
        });
    }

    /// `BookCommand.execute`.
    fn run(&self, host: &mut dyn ServerHost, player: PlayerRef, book: &str, command: &Command) {
        let id = player.uuid();
        let marks: Marks = MARKS.get(host, id).unwrap_or_default();
        if !marks.may_run(book, &command.id, command.max_uses) {
            let why = command.failure.as_deref().unwrap_or(i18n::DEFAULT_FAILURE_MESSAGE);
            return notice::say(host, player, why, "red");
        }
        let line = command.command.strip_prefix('/').unwrap_or(&command.command);
        let done = match command.quiet {
            true => player.entity().run_command_silent(host, line, PermissionLevel::Gamemasters),
            false => player.entity().run_command(host, line, PermissionLevel::Gamemasters),
        };
        if !done {
            return log::error(&format!("Command [{}] was executed, but failed.", command.id));
        }
        self.with_marks(host, id, |marks| {
            let used = marks.book(book).used_commands.entry(command.id.clone()).or_default();
            *used = used.saturating_add(1);
        });
        if let Some(success) = &command.success {
            notice::say(host, player, success, "green");
        }
    }

    /// `ResearchActions.perform`.
    fn perform(&self, host: &mut dyn ServerHost, player: PlayerRef, node: &str, fact: &str) -> Done {
        let made = self.made(host);
        let data = &made.shelf.research;
        let Some(state) = self.state(host, player.uuid()) else { return Done::Invalid };
        let (Some(node), Some(action)) = (data.node(node), data.action(fact)) else { return Done::Invalid };
        let may = |state: &State| {
            let index = state.stage_index(&node.id);
            let needs = |stage: usize| node.stages.get(stage).is_some_and(|stage| stage.needs.facts.iter().any(|id| id == fact));
            if !state.nodes.contains(&node.id) || index < 1 {
                return false;
            }
            match action.repeatable {
                true => (0..node.stages.len()).find(|stage| needs(*stage)).is_some_and(|stage| index > stage as i32),
                false => needs(index as usize - 1) && !state.facts.contains(fact),
            }
        };
        if !may(&state) {
            return Done::Invalid;
        }
        if !action.effects.iter().all(|effect| pay::is_available(host, player, effect)) {
            return Done::Unavailable;
        }
        let Some(reserved) = pay::reserve(host, player, &action.cost) else { return Done::Unaffordable };
        let changed = self.change(host, player, NORMAL, |change| {
            if action.grants_fact {
                change.grant_fact(fact);
            }
            for effect in &action.effects {
                change.effect(effect);
            }
        });
        if !changed {
            return Done::Unavailable;
        }
        pay::pay(host, player, &action.cost, reserved);
        Done::Performed
    }
}

/// For somebody who gives themselves research.
const ALWAYS: How = How { toasts: true, reevaluate: true, marks: Some(Mark::Always) };
