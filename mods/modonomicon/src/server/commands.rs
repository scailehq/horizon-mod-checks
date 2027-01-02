//! `/modonomicon`, for moderators.
use super::{How, Mark, Server, done_advancements, replay};
use crate::i18n;
use crate::ids::{self, ID};
use crate::log;
use crate::marks::RESEARCH;
use crate::model::Book;
use crate::model::condition::{Condition, Kind};
use crate::network::Told;
use crate::research::data::{Data, Graph};
use crate::research::state::Change;
use mod_api::{
    AttachmentError, Command, CommandArgumentError, CommandArgumentKind, CommandArgumentType, CommandArgumentValue, CommandInvocation, CommandSender,
    CommandSuggestion, Flow, PlayerRef, Registrar, ServerHost, Text,
};
use mod_api::text::TextClick;
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

const MODERATORS: u8 = 1;

pub fn all() -> Vec<Command> {
    let all = [
        "reload",
        "research reset",
        "research reset book <book_id:modonomicon:book>",
        "research reset graph <graph_id:modonomicon:graph>",
        "research grant fact <fact_id:modonomicon:fact>",
        "research revoke fact <fact_id:modonomicon:fact>",
        "research unlock node <node_id:modonomicon:node>",
        "research lock node <node_id:modonomicon:node>",
        "research set value <value_id:modonomicon:value> <amount:modonomicon:amount>",
        // The original has the word twice.
        "research set stage stage <player:modonomicon:player> <node:modonomicon:node_word> <stageIndex:modonomicon:amount>",
    ]
    .map(|usage| Command::op(&format!("{ID} {usage}"), MODERATORS));
    // The original only guards what comes after the first word, so everybody sees that there is such a command.
    std::iter::once(Command::new(ID)).chain(all).collect()
}

#[derive(Clone, Copy, PartialEq)]
enum Names {
    Book,
    Graph,
    Fact,
    Node,
    Value,
}

/// `IdentifierArgument` with the names that there are.
struct Name(Names, Arc<Server>);
/// `StringArgumentType.word()` for the name of a player, or of a node.
struct Word(Option<Names>, Arc<Server>);
struct Amount;

pub fn register(registrar: &mut dyn Registrar, server: &Arc<Server>) {
    let names = [
        ("book", Names::Book),
        ("graph", Names::Graph),
        ("fact", Names::Fact),
        ("node", Names::Node),
        ("value", Names::Value),
    ];
    for (name, kind) in names {
        registrar.register_command_argument(name, Name(kind, server.clone()));
    }
    registrar.register_command_argument("player", Word(None, server.clone()));
    registrar.register_command_argument("node_word", Word(Some(Names::Node), server.clone()));
    registrar.register_command_argument("amount", Amount);
}

impl Names {
    fn list(self, server: &Server) -> Vec<String> {
        let Some(made) = super::lock(&server.read.made).clone() else { return Vec::new() };
        let data = &made.shelf.research;
        match self {
            Names::Book => made.shelf.books.iter().map(|book| book.id.clone()).collect(),
            Names::Graph => data.graphs.keys().cloned().collect(),
            Names::Fact => data.facts.keys().cloned().collect(),
            Names::Node => data.nodes.iter().map(|node| node.id.clone()).collect(),
            Names::Value => data.values.keys().cloned().collect(),
        }
    }
}

/// `SharedSuggestionProvider.suggestResource`.
fn suggest(names: Vec<String>, typed: &str) -> Vec<CommandSuggestion> {
    fn fits(typed: &str, name: &str) -> bool {
        let parts = name.match_indices(['.', '_', '/']).map(|(at, _)| &name[at + 1..]);
        name.starts_with(typed) || { parts }.any(|part| part.starts_with(typed))
    }
    let low = typed.to_lowercase();
    let wanted = |name: &String| match name.split_once(':') {
        Some((space, path)) if !low.contains(':') => fits(&low, space) || fits(&low, path),
        _ => fits(&low, name),
    };
    let mut names: Vec<String> = names.into_iter().filter(|name| wanted(name) && name != typed).collect();
    names.sort();
    names.iter().map(CommandSuggestion::new).collect()
}

impl CommandArgumentType for Name {
    fn kind(&self) -> CommandArgumentKind {
        CommandArgumentKind::Id
    }

    fn parse(&self, typed: &str) -> Result<String, CommandArgumentError> {
        ids::parse(typed).map_err(|_| CommandArgumentError::new(Text::translate("argument.id.invalid", Vec::new())))
    }

    fn suggest(&self, _: Option<&CommandSender>, typed: &str) -> Vec<CommandSuggestion> {
        suggest(self.0.list(&self.1), typed)
    }
}

impl CommandArgumentType for Word {
    fn kind(&self) -> CommandArgumentKind {
        CommandArgumentKind::Word
    }

    fn parse(&self, typed: &str) -> Result<String, CommandArgumentError> {
        Ok(typed.to_owned())
    }

    fn suggest(&self, _: Option<&CommandSender>, typed: &str) -> Vec<CommandSuggestion> {
        if let Some(names) = self.0 {
            return suggest(names.list(&self.1), typed);
        }
        let mut names: Vec<String> = super::lock(&self.1.players).values().map(|track| track.name.clone()).collect();
        // `SharedSuggestionProvider.suggest`.
        names.retain(|name| name.to_lowercase().starts_with(&typed.to_lowercase()) && name != typed);
        names.sort();
        names.iter().map(CommandSuggestion::new).collect()
    }
}

impl CommandArgumentType for Amount {
    fn kind(&self) -> CommandArgumentKind {
        CommandArgumentKind::Integer { min: Some(0), max: None }
    }

    fn parse(&self, typed: &str) -> Result<String, CommandArgumentError> {
        Ok(typed.to_owned())
    }

    fn suggest(&self, _: Option<&CommandSender>, _: &str) -> Vec<CommandSuggestion> {
        Vec::new()
    }
}

fn argument<'a>(command: &'a CommandInvocation, name: &str) -> &'a str {
    match command.argument(name) {
        Some(CommandArgumentValue::Custom { value, .. }) => value,
        _ => "",
    }
}

const QUIET: How = How { toasts: false, reevaluate: true, marks: Some(Mark::Always) };
const ONLY_THAT: How = How { toasts: false, reevaluate: false, marks: Some(Mark::Always) };

type Answer = Result<Text, Text>;

/// What a command does to a player.
enum Order {
    Words { words: Vec<String>, name: String, amount: String },
    Stage { node: String, number: i32 },
}

/// With regions on, a player far away can only be changed in their own region, a moment later.
#[derive(Default)]
pub struct Orders {
    last: u64,
    waiting: HashMap<u64, (u128, Order)>,
}

impl Orders {
    pub fn forget(&mut self, player: u128) {
        self.waiting.retain(|_, order| order.0 != player);
    }
}

impl Server {
    pub fn command(&self, host: &mut dyn ServerHost, command: &CommandInvocation) -> Flow {
        let words: Vec<&str> = command.literals.iter().map(String::as_str).collect();
        let Some((&ID, words)) = words.split_first() else { return Flow::Continue };
        if words.is_empty() {
            unfinished(host, command.player());
            return Flow::Cancel;
        }
        if words == ["research", "set", "stage", "stage"] {
            self.set_stage(host, command);
            return Flow::Cancel;
        }
        // `fact_id` and so on: called after the kind of thing that it names.
        let name = words.get(2).map_or("", |kind| argument(command, &format!("{kind}_id")));
        match self.run_words(host, words, name, argument(command, "amount"), command.player()) {
            Ok(done) => {
                let _ = host.commands().feedback_broadcast(done);
            }
            Err(why) => {
                let _ = host.mod_command_fail(why);
            }
        }
        Flow::Cancel
    }

    fn run_words(&self, host: &mut dyn ServerHost, words: &[&str], name: &str, amount: &str, player: Option<PlayerRef>) -> Answer {
        let made = self.made(host);
        let data = &made.shelf.research;
        let named = |key: &str| Text::translate(key, vec![Text::literal(name)]);
        // First whether there is such a thing, then who it is for, as in the original.
        let known = match words {
            ["research", _, "book"] => made.shelf.book(name).is_some().then_some(()).ok_or(i18n::ERROR_UNKNOWN_BOOK),
            ["research", _, "fact"] => data.facts.contains_key(name).then_some(()).ok_or(i18n::ERROR_UNKNOWN_FACT),
            ["research", _, "node"] => data.node(name).map(|_| ()).ok_or(i18n::ERROR_UNKNOWN_NODE),
            ["research", _, "value"] => data.values.contains_key(name).then_some(()).ok_or(i18n::ERROR_UNKNOWN_VALUE),
            ["research", _, "graph"] if !data.graphs.contains_key(name) => {
                return Err(Text::literal(format!("Unknown graph: {name}")));
            }
            _ => Ok(()),
        };
        known.map_err(named)?;
        // The console is nobody: the original stops there with an error of its own.
        let player = player.ok_or_else(|| Text::translate("command.failed", Vec::new()))?;
        let said = match words {
            ["reload"] => Text::translate(i18n::RELOAD_REQUESTED, Vec::new()),
            ["research", "reset"] => Text::translate(i18n::SUCCESS_RESET_RESEARCH, Vec::new()),
            ["research", "reset", _] => named(i18n::SUCCESS_RESET_BOOK),
            ["research", "grant", _] => named(i18n::SUCCESS_GRANT_FACT),
            ["research", "revoke", _] => named(i18n::SUCCESS_REVOKE_FACT),
            ["research", "unlock", _] => named(i18n::SUCCESS_UNLOCK_NODE),
            ["research", "lock", _] => named(i18n::SUCCESS_LOCK_NODE),
            ["research", "set", _] => {
                let amount: i32 = amount.parse().unwrap_or(0);
                Text::translate(i18n::SUCCESS_SET_VALUE, vec![Text::literal(name), Text::literal(amount.to_string())])
            }
            _ => return Err(Text::translate("command.unknown.command", Vec::new())),
        };
        let words = words.iter().map(ToString::to_string).collect();
        self.order(host, player, Order::Words { words, name: name.to_owned(), amount: amount.to_owned() });
        Ok(said)
    }

    /// Does it now, or in the part of the world where that player is.
    fn order(&self, host: &mut dyn ServerHost, player: PlayerRef, order: Order) {
        if !matches!(RESEARCH.get(host, player.uuid()), Err(AttachmentError::MissingHolder)) {
            return self.obey(host, player, order);
        }
        let token = {
            let mut orders = super::lock(&self.orders);
            orders.last += 1;
            let token = orders.last;
            orders.waiting.insert(token, (player.uuid(), order));
            token
        };
        if !matches!(host.schedule_entity_task(player.entity(), 0, token), Ok(Some(_))) {
            super::lock(&self.orders).waiting.remove(&token);
            log::error("A command can't be given to a player in another part of the world");
        }
    }

    /// The part of the world where that player is has its turn.
    pub fn ordered(&self, host: &mut dyn ServerHost, token: u64) {
        let order = super::lock(&self.orders).waiting.remove(&token);
        if let Some((player, order)) = order
            && let Some(player) = host.player(player)
        {
            self.obey(host, player, order);
        }
    }

    fn obey(&self, host: &mut dyn ServerHost, player: PlayerRef, order: Order) {
        match order {
            Order::Stage { node, number } => {
                let how = How { toasts: false, reevaluate: true, marks: None };
                self.change(host, player, how, |change| {
                    let data = change.data;
                    change.state.set_stage(data, &node, number);
                });
            }
            Order::Words { words, name, amount } => {
                let words: Vec<&str> = words.iter().map(String::as_str).collect();
                self.do_words(host, &words, &name, &amount, player);
            }
        }
    }

    fn do_words(&self, host: &mut dyn ServerHost, words: &[&str], name: &str, amount: &str, player: PlayerRef) {
        let made = self.made(host);
        let data = &made.shelf.research;
        match words {
            ["reload"] => self.tell(host, player, &Told::ReloadResources),
            ["research", "reset"] => {
                let done = done_advancements(host, player);
                self.change(host, player, ONLY_THAT, |change| {
                    change.state = Default::default();
                    replay(change, &done);
                });
            }
            ["research", "reset", "book"] => {
                let nodes = made.shelf.book(name).map(|book| nodes_of(book)).unwrap_or_default();
                let graphs = data.graphs.iter().filter(|graph| !graph.1.nodes.is_disjoint(&nodes));
                let graphs: Vec<(&String, &Graph)> = graphs.collect();
                let names: Vec<&str> = graphs.iter().map(|graph| graph.0.as_str()).collect();
                log::info(&format!(
                    "Reset book research for {name}: graphs={}, referencedNodes={}",
                    listed(names),
                    listed(nodes.iter().map(String::as_str))
                ));
                self.change(host, player, QUIET, |change| graphs.iter().for_each(|graph| reset(change, graph.1)));
            }
            ["research", "reset", "graph"] => {
                let Some(graph) = data.graphs.get(name) else { return };
                let all = [&graph.nodes, &graph.facts, &graph.values].map(|ids| listed(ids.iter().map(String::as_str)));
                log::info(&format!("Reset graph research for {name}: nodes={}, facts={}, values={}", all[0], all[1], all[2]));
                self.change(host, player, QUIET, |change| reset(change, graph));
            }
            ["research", "grant", "fact"] => {
                self.grant(host, player, name);
            }
            ["research", "revoke", "fact"] => {
                self.change(host, player, QUIET, |change| {
                    change.state.facts.remove(name);
                });
            }
            ["research", "unlock", "node"] => {
                self.change(host, player, ONLY_THAT, |change| {
                    change.state.nodes.insert(name.to_owned());
                });
            }
            ["research", "lock", "node"] => {
                self.change(host, player, QUIET, |change| {
                    lock_node(change, name);
                    let data: &Data = change.data;
                    let Some(node) = data.node(name) else { return };
                    node.needs.facts.iter().for_each(|fact| {
                        change.state.facts.remove(fact);
                    });
                    for value in &node.needs.values {
                        change.state.values.insert(value.value.clone(), 0);
                    }
                });
            }
            ["research", "set", "value"] => {
                let amount: i32 = amount.parse().unwrap_or(0);
                self.change(host, player, QUIET, |change| {
                    change.state.values.insert(name.to_owned(), amount);
                });
            }
            _ => {}
        }
    }

    /// `SetStageCommand`.
    fn set_stage(&self, host: &mut dyn ServerHost, command: &CommandInvocation) {
        let [name, node, index] = ["player", "node", "stageIndex"].map(|part| argument(command, part));
        // A word has no colon, so this only ever finds nodes of `minecraft`: the original has that too.
        let Ok(node) = ids::parse(node) else {
            let _ = host.mod_command_fail(Text::translate("command.failed", Vec::new()));
            return;
        };
        let made = self.made(host);
        if made.shelf.research.node(&node).is_none() {
            let _ = host.mod_command_fail(Text::translate(i18n::ERROR_UNKNOWN_NODE, vec![Text::literal(node)]));
            return;
        }
        let Some(player) = host.players().player_by_name(name) else {
            let _ = host.mod_command_fail(Text::translate("commands.player.unknown", Vec::new()));
            return;
        };
        let number: i32 = index.parse().unwrap_or(0);
        self.order(host, player, Order::Stage { node: node.clone(), number });
        let said = [name, node.as_str(), index].map(Text::literal).into();
        let _ = host.commands().feedback(Text::translate("modonomicon.command.stage.set", said));
    }
}

/// What the game itself says to only the first word of a command. Horizon leaves the second line out.
fn unfinished(host: &mut dyn ServerHost, player: Option<PlayerRef>) {
    const WHY: &str = "command.unknown.command";
    let Some(player) = player else {
        let _ = host.mod_command_fail(Text::translate(WHY, Vec::new()));
        return;
    };
    let clickable = |mut text: Text, color: &str| {
        text.style.color = Some(color.to_owned());
        text.style.click = Some(TextClick::SuggestCommand(format!("/{ID}")));
        text
    };
    super::notice::say(host, player, WHY, "red");
    let typed = clickable(Text::literal(format!("...{}", &ID[ID.len() - 10..])), "gray");
    let mut here = clickable(Text::translate("command.context.here", Vec::new()), "red");
    here.style.italic = Some(true);
    let _ = host.mod_command_fail(typed.append(here));
}

fn lock_node(change: &mut Change, node: &str) {
    let data = change.data;
    change.state.nodes.remove(node);
    change.state.set_stage(data, node, 0);
}

fn reset(change: &mut Change, graph: &Graph) {
    graph.nodes.iter().for_each(|node| lock_node(change, node));
    change.state.facts.retain(|fact| !graph.facts.contains(fact));
    change.state.values.extend(graph.values.iter().map(|value| (value.clone(), 0)));
}

/// As Java writes a set.
fn listed<'a>(names: impl IntoIterator<Item = &'a str>) -> String {
    format!("[{}]", names.into_iter().collect::<Vec<_>>().join(", "))
}

/// `collectNodeIdsFromBook`.
fn nodes_of(book: &Book) -> BTreeSet<String> {
    fn collect(condition: &Condition, nodes: &mut BTreeSet<String>) {
        match &condition.kind {
            Kind::NodeUnlocked(node) | Kind::StageCompleted { node, .. } => {
                nodes.insert(node.clone());
            }
            Kind::And(all) | Kind::Or(all) => all.iter().for_each(|condition| collect(condition, nodes)),
            Kind::Not(condition) => collect(condition, nodes),
            _ => {}
        }
    }
    let mut nodes = BTreeSet::new();
    for entry in book.entries.values() {
        collect(&entry.condition, &mut nodes);
        collect(&entry.marker_condition, &mut nodes);
        entry.pages().iter().for_each(|page| collect(&page.condition, &mut nodes));
    }
    nodes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggestions_start_at_any_part_of_a_name() {
        let names = || ["a:first/book", "b:second_book", "book:third"].map(str::to_owned).to_vec();
        let found = |typed: &str| suggest(names(), typed).into_iter().map(|one| one.text).collect::<Vec<_>>();
        assert_eq!(found("bo"), ["a:first/book", "b:second_book", "book:third"]);
        assert_eq!(found("SEC"), ["b:second_book"]);
        assert_eq!(found("a:f"), ["a:first/book"]);
        assert_eq!(found("a:first/book"), [""; 0]);
        assert_eq!(found("ook"), [""; 0]);
    }
}
