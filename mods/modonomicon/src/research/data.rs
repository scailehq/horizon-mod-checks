//! What there is to find out, `ResearchData`: facts, numbers, nodes with stages, and what gives them.
use super::cost::{Cost, ranged};
use super::state::State;
use super::tooltip::{self, Line};
use crate::ids::{self, own};
use crate::items::Matcher;
use crate::json::{self, Object, Read, Result, Value, need, object, or};
use crate::log;
use crate::model::{Icon, Known};
use mod_api::{ItemStack, Text};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    GrantFact(String),
    AddValue { value: String, amount: i32 },
    GiveItem { stack: ItemStack, only_when_absent: bool },
    Experience { amount: i32, levels: bool },
    Function(String),
}

impl Effect {
    fn read(value: &Value, known: &dyn Known) -> Result<Effect> {
        let json = object(value);
        let kind = json::id(json, "type")?;
        Ok(match kind.strip_prefix("modonomicon:").unwrap_or(&kind) {
            "grant_fact" => Effect::GrantFact(json::id(json, "fact")?),
            "add_value" => {
                Effect::AddValue { value: json::id(json, "value")?, amount: ranged(or(json, "amount", 1)?, 1, i32::MAX)? }
            }
            "give_item" => Effect::GiveItem {
                stack: known.stack(json.get("stack").ok_or("No key stack")?)?,
                only_when_absent: or(json, "require_absent", false)?,
            },
            "experience" => Effect::Experience {
                amount: ranged(need(json, "amount")?, 1, i32::MAX)?,
                levels: or(json, "levels", false)?,
            },
            "function" => Effect::Function(json::id(json, "function")?),
            _ => return Err(format!("Unknown research effect type {kind}")),
        })
    }

    fn list(json: &Object, known: &dyn Known) -> Result<Vec<Effect>> {
        json::list(json, "effects")?.iter().map(|effect| Effect::read(effect, known)).collect()
    }
}

/// `ResearchAction`: what a player can do in a book for a fact.
#[derive(Clone, Debug, PartialEq)]
pub struct Action {
    pub cost: Vec<Cost>,
    pub effects: Vec<Effect>,
    pub grants_fact: bool,
    pub repeatable: bool,
}

/// `ResearchToastDefinition`.
#[derive(Clone, Debug, PartialEq)]
pub struct Toast {
    pub title: String,
    pub arguments: Vec<Text>,
    pub description: Option<String>,
    pub icon: Option<Icon>,
}

/// `ResearchDisplay`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Display {
    pub icon: Option<Icon>,
    pub title: Option<Text>,
    pub description: Option<Text>,
    pub group: Option<String>,
    pub action: Option<Action>,
    pub tooltip: Option<Vec<Line>>,
}

fn toast(json: &Object, known: &dyn Known) -> Result<Option<Toast>> {
    if !json.contains_key("toast") {
        return Ok(None);
    }
    let json = json::need_object(json, "toast")?;
    let arguments = json::list(json, "title_args")?.iter().map(|text| known.text(text));
    Ok(Some(Toast {
        title: need(json, "title")?,
        arguments: arguments.collect::<Result<_>>()?,
        description: json::maybe(json, "description")?,
        icon: json.get("icon").map(|icon| Icon::read(icon, known)).transpose()?,
    }))
}

fn display(json: &Object, known: &dyn Known) -> Result<Display> {
    if !json.contains_key("display") {
        return Ok(Display::default());
    }
    let json = json::need_object(json, "display")?;
    let text = |name: &str| json.get(name).map(|text| known.text(text)).transpose();
    let action = match json.get("action") {
        None => None,
        Some(_) => {
            let json = json::need_object(json, "action")?;
            let action = Action {
                cost: Cost::list(json.get("cost"), known)?,
                effects: Effect::list(json, known)?,
                grants_fact: or(json, "grants_fact", false)?,
                repeatable: or(json, "repeatable", false)?,
            };
            if !action.grants_fact && !action.repeatable {
                return Err("A research action must grant its fact or be repeatable, a one-time action without \
                            grants_fact is not recorded"
                    .to_owned());
            }
            Some(action)
        }
    };
    Ok(Display {
        icon: json.get("icon").map(|icon| Icon::read(icon, known)).transpose()?,
        title: text("title")?,
        description: text("description")?,
        group: json::maybe_id(json, "group")?,
        action,
        tooltip: json.get("tooltip").map(tooltip::read).transpose()?,
    })
}

/// `ResearchFactDefinition` and `ResearchValueDefinition`.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub id: String,
    pub toast: Option<Toast>,
    pub display: Display,
}

impl Finding {
    fn read(value: &Value, known: &dyn Known) -> Result<Finding> {
        let json = object(value);
        Ok(Finding { id: json::id(json, "id")?, toast: toast(json, known)?, display: display(json, known)? })
    }
}

/// `ValueRequirement`: a number that has to be at least this much.
#[derive(Clone, Debug, PartialEq)]
pub struct AtLeast {
    pub value: String,
    pub threshold: i32,
}

/// What has to be known.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Needs {
    pub facts: Vec<String>,
    pub values: Vec<AtLeast>,
}

impl Needs {
    fn read(json: &Object) -> Result<Needs> {
        let facts = json::list(json, "required_facts")?.iter();
        let values = json::list(json, "required_values")?.iter().map(|value| {
            let json = object(value);
            Ok(AtLeast { value: json::id(json, "value_id")?, threshold: ranged(need(json, "threshold")?, 1, i32::MAX)? })
        });
        Ok(Needs {
            facts: facts.map(|id| json::Id::read("required_facts", id).map(|id| id.0)).collect::<Result<_>>()?,
            values: values.collect::<Result<_>>()?,
        })
    }

    /// Names that aren't known. `owner` says who asks for them.
    fn check(&self, data: &Data, owner: &str) -> Result<()> {
        for id in &self.facts {
            if !data.facts.contains_key(id) {
                return Err(format!("Unknown fact '{id}' referenced by {owner}"));
            }
        }
        for value in &self.values {
            let id = &value.value;
            if !data.values.contains_key(id) {
                return Err(format!("Unknown value '{id}' referenced by {owner}"));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stage {
    pub id: String,
    pub needs: Needs,
    pub toast: Option<Toast>,
    pub display: Display,
    /// A player has to press a button for it, and pay.
    pub manual: Option<Vec<Cost>>,
    pub effects: Vec<Effect>,
}

impl Stage {
    fn read(value: &Value, known: &dyn Known) -> Result<Stage> {
        let json = object(value);
        let manual = match json.get("completion") {
            None => None,
            Some(_) => {
                let json = json::need_object(json, "completion")?;
                let cost = Cost::list(json.get("cost"), known)?;
                match or(json, "mode", "auto".to_owned())?.as_str() {
                    "auto" if !cost.is_empty() => {
                        return Err("A cost can only be set on a manual stage completion".to_owned());
                    }
                    "auto" => None,
                    "manual" => Some(cost),
                    mode => return Err(format!("Unknown stage completion mode '{mode}'")),
                }
            }
        };
        Ok(Stage {
            id: json::id(json, "id")?,
            needs: Needs::read(json)?,
            toast: toast(json, known)?,
            display: display(json, known)?,
            manual,
            effects: Effect::list(json, known)?,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub id: String,
    pub needs: Needs,
    pub stages: Vec<Stage>,
    /// Node and stage.
    pub needs_stages: Vec<(String, String)>,
    pub toast: Option<Toast>,
    pub display: Display,
}

impl Node {
    fn read(value: &Value, known: &dyn Known) -> Result<Node> {
        let json = object(value);
        let stages = json::list(json, "stages")?.iter().map(|stage| Stage::read(stage, known));
        let needs_stages = json::list(json, "required_stages")?.iter().map(|stage| {
            let json = object(stage);
            Ok((json::id(json, "node_id")?, json::id(json, "stage_id")?))
        });
        Ok(Node {
            id: json::id(json, "id")?,
            needs: Needs::read(json)?,
            stages: stages.collect::<Result<_>>()?,
            needs_stages: needs_stages.collect::<Result<_>>()?,
            toast: toast(json, known)?,
            display: display(json, known)?,
        })
    }
}

/// `TriggerType` with its target: what has to happen.
#[derive(Clone, Debug, PartialEq)]
pub enum Trigger {
    EntryViewedOnce(String),
    ItemCrafted(Matcher),
    ItemAcquired(Matcher),
    ItemUsed(Matcher),
    Advancement(String),
}

impl Trigger {
    pub fn kind(&self) -> &'static str {
        match self {
            Trigger::EntryViewedOnce(_) => "modonomicon:entry_viewed_once",
            Trigger::ItemCrafted(_) => "modonomicon:item_crafted",
            Trigger::ItemAcquired(_) => "modonomicon:item_acquired",
            Trigger::ItemUsed(_) => "modonomicon:item_used",
            Trigger::Advancement(_) => "modonomicon:advancement",
        }
    }
}

/// What a hook gives.
#[derive(Clone, Debug, PartialEq)]
pub enum Gives {
    Fact(String),
    Value { id: String, increment: i32 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hook {
    pub id: String,
    pub trigger: Trigger,
    pub gives: Gives,
    /// How many of the used item go away.
    pub consume: i32,
}

impl Hook {
    fn read(value: &Value, known: &dyn Known) -> Result<Hook> {
        let json = object(value);
        let (id, kind) = (json::id(json, "id")?, json::id(json, "trigger_type")?);
        let item = || Matcher::read(json.get("trigger_target").ok_or("No key trigger_target")?, known);
        let name = || json::id(json, "trigger_target");
        let trigger = match kind.strip_prefix("modonomicon:").unwrap_or(&kind) {
            "entry_viewed_once" => Trigger::EntryViewedOnce(name()?),
            "item_crafted" => Trigger::ItemCrafted(item()?),
            "item_acquired" => Trigger::ItemAcquired(item()?),
            "item_used" => Trigger::ItemUsed(item()?),
            "advancement" => Trigger::Advancement(name()?),
            _ => return Err(format!("Unknown trigger type {kind}")),
        };
        let increment = or(json, "increment", 1)?;
        let gives = match (json::maybe_id(json, "fact_id")?, json::maybe_id(json, "value_id")?) {
            (Some(fact), None) => Gives::Fact(fact),
            (None, Some(id)) => Gives::Value { id, increment },
            (None, None) => return Err(format!("Hook '{id}' must have exactly one of fact_id or value_id")),
            _ => return Err(format!("Hook '{id}' cannot have both fact_id and value_id")),
        };
        Ok(Hook { id, trigger, gives, consume: ranged(or(json, "consume", 0)?, 0, i32::MAX)? })
    }
}

/// `ResearchGroupDefinition`: a heading over things to do.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub id: String,
    pub icon: String,
    pub title: Text,
    pub description: Option<Text>,
    pub sort: i32,
    pub triggers: Vec<String>,
}

impl Group {
    fn read(value: &Value, known: &dyn Known) -> Result<Group> {
        let json = object(value);
        let triggers = json::list(json, "trigger_types")?.iter();
        Ok(Group {
            id: json::id(json, "id")?,
            icon: json::id(json, "icon")?,
            title: known.text(json.get("title").ok_or("No key title")?)?,
            description: json.get("description").map(|text| known.text(text)).transpose()?,
            sort: or(json, "sort_order", 0)?,
            triggers: triggers.map(|id| json::Id::read("trigger_types", id).map(|id| id.0)).collect::<Result<_>>()?,
        })
    }

    /// `ResearchGroups.builtins`.
    fn standard() -> Vec<Group> {
        let group = |name: &str, sort: i32, triggers: &[&str]| {
            let key = ids::description("research_group", &own(name));
            Group {
                id: own(name),
                icon: own(&format!("modonomicon/scholarship/groups/{name}")),
                description: Some(Text::translate(format!("{key}.description"), Vec::new())),
                title: Text::translate(key, Vec::new()),
                sort,
                triggers: triggers.iter().map(|kind| own(kind)).collect(),
            }
        };
        vec![
            group("research", 0, &[]),
            group("items", 10, &["item_crafted", "item_acquired"]),
            group("knowledge", 20, &["entry_viewed_once", "advancement", "item_used"]),
            group("progress", 30, &[]),
            group("effects", 100, &[]),
        ]
    }
}

/// What the files of one folder have: `/modonomicon research reset` can take back a whole graph.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Graph {
    pub facts: BTreeSet<String>,
    pub nodes: BTreeSet<String>,
    pub values: BTreeSet<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Data {
    pub facts: HashMap<String, Finding>,
    pub values: HashMap<String, Finding>,
    /// In the order of the files.
    pub nodes: Vec<Node>,
    pub hooks: Vec<Hook>,
    /// By their number.
    pub groups: Vec<Group>,
    pub graphs: BTreeMap<String, Graph>,
    /// The node of a stage, and its place there.
    pub stages: HashMap<String, (String, usize)>,
    places: HashMap<String, usize>,
}

fn unique<'a>(ids: impl Iterator<Item = &'a str>, kind: &str) -> Result<()> {
    let (mut seen, mut twice) = (HashSet::new(), Vec::new());
    for id in ids {
        if !seen.insert(id) && !twice.contains(&id) {
            twice.push(id);
        }
    }
    match twice.is_empty() {
        true => Ok(()),
        false => Err(format!("Duplicate {kind} id(s): [{}]", twice.join(", "))),
    }
}

/// The files of `modonomicon/research`, by name without the folder and `.json`, sorted by their whole name. A player's
/// game gets them like this from the server.
pub type Files = Vec<(String, Value)>;

pub fn sorted(mut files: Files) -> Files {
    files.sort_by(|a, b| a.0.cmp(&b.0));
    files
}

impl Data {
    /// An error means that nothing of it can be used.
    pub fn read(files: &Files, known: &dyn Known) -> Result<Data> {
        let data = Data::read_quietly(files, known)?;
        data.warn_of_double_triggers();
        Ok(data)
    }

    pub fn read_quietly(files: &Files, known: &dyn Known) -> Result<Data> {
        let (mut data, mut groups) = (Data::default(), Vec::new());
        let (mut facts, mut values): (Vec<Finding>, Vec<Finding>) = Default::default();
        for (file, json) in files {
            let path = ids::path(file);
            let Some((folder, name)) = path.rsplit_once('/') else {
                return Err(format!("begin 0, end -1, length {}", path.len()));
            };
            let folder = folder.strip_prefix("generated/").unwrap_or(folder);
            let graph = || format!("{}:{folder}", ids::namespace(file));
            let list = || json.as_array().ok_or_else(|| format!("Not a list in {file}"));
            let at = |why: String| format!("{file}: {why}");
            match name {
                "facts" => {
                    let graph = data.graphs.entry(graph()).or_default();
                    for one in list()? {
                        let one = Finding::read(one, known).map_err(at)?;
                        graph.facts.insert(one.id.clone());
                        facts.push(one);
                    }
                }
                "values" => {
                    let graph = data.graphs.entry(graph()).or_default();
                    for one in list()? {
                        let one = Finding::read(one, known).map_err(at)?;
                        graph.values.insert(one.id.clone());
                        values.push(one);
                    }
                }
                "nodes" => {
                    let graph = data.graphs.entry(graph()).or_default();
                    for one in list()? {
                        let one = Node::read(one, known).map_err(at)?;
                        graph.nodes.insert(one.id.clone());
                        data.nodes.push(one);
                    }
                }
                "hooks" => {
                    for one in list()? {
                        data.hooks.push(Hook::read(one, known).map_err(at)?);
                    }
                }
                "groups" => {
                    for one in list()? {
                        groups.push(Group::read(one, known).map_err(at)?);
                    }
                }
                _ => {}
            }
        }
        unique(facts.iter().map(|one| one.id.as_str()), "fact")?;
        unique(data.nodes.iter().map(|one| one.id.as_str()), "node")?;
        unique(values.iter().map(|one| one.id.as_str()), "value")?;
        unique(data.hooks.iter().map(|one| one.id.as_str()), "hook")?;
        unique(data.nodes.iter().flat_map(|node| &node.stages).map(|stage| stage.id.as_str()), "stage")?;
        unique(groups.iter().map(|one| one.id.as_str()), "group")?;
        data.facts = facts.into_iter().map(|one| (one.id.clone(), one)).collect();
        data.values = values.into_iter().map(|one| (one.id.clone(), one)).collect();
        data.places = data.nodes.iter().enumerate().map(|(at, node)| (node.id.clone(), at)).collect();
        for node in &data.nodes {
            for (at, stage) in node.stages.iter().enumerate() {
                data.stages.insert(stage.id.clone(), (node.id.clone(), at));
            }
        }
        data.check()?;
        let mut all = Group::standard();
        for group in groups {
            match all.iter_mut().find(|old| old.id == group.id) {
                Some(old) => *old = group,
                None => all.push(group),
            }
        }
        all.sort_by(|a, b| a.sort.cmp(&b.sort).then_with(|| a.id.cmp(&b.id)));
        data.groups = all;
        Ok(data)
    }

    fn check(&self) -> Result<()> {
        for hook in &self.hooks {
            let (kind, id, there) = match &hook.gives {
                Gives::Fact(id) => ("fact", id, self.facts.contains_key(id)),
                Gives::Value { id, .. } => ("value", id, self.values.contains_key(id)),
            };
            if !there {
                return Err(format!("Unknown {kind} '{id}' referenced by hook '{}'", hook.id));
            }
        }
        for node in &self.nodes {
            let owner = format!("node '{}'", node.id);
            node.needs.check(self, &owner)?;
            for (other, stage) in &node.needs_stages {
                let by = format!("referenced by stage dependency in {owner}");
                if !self.places.contains_key(other) {
                    return Err(format!("Unknown node '{other}' {by}"));
                }
                if !self.stages.contains_key(stage) {
                    return Err(format!("Unknown stage '{stage}' {by}"));
                }
            }
            for stage in &node.stages {
                stage.needs.check(self, &format!("stage '{}' in {owner}", stage.id))?;
            }
        }
        Ok(())
    }

    fn warn_of_double_triggers(&self) {
        let mut taken: HashMap<&str, &str> = HashMap::new();
        for group in &self.groups {
            for kind in &group.triggers {
                let first = *taken.entry(kind).or_insert(&group.id);
                if first != group.id {
                    let id = &group.id;
                    log::warn(&format!(
                        "Trigger type '{kind}' is claimed by groups '{first}' and '{id}', using '{first}'"
                    ));
                }
            }
        }
    }

    pub fn node(&self, id: &str) -> Option<&Node> {
        self.places.get(id).map(|at| &self.nodes[*at])
    }

    pub fn group(&self, id: &str) -> Option<&Group> {
        self.groups.iter().find(|group| group.id == id)
    }

    /// `groupForTriggerType`.
    pub fn group_of(&self, trigger: &str) -> Option<&Group> {
        self.groups.iter().find(|group| group.triggers.iter().any(|kind| kind == trigger))
    }

    pub fn action(&self, fact: &str) -> Option<&Action> {
        self.facts.get(fact)?.display.action.as_ref()
    }
}

impl Hook {
    /// Whether it gives a fact that the player doesn't know.
    pub fn waits(&self, state: &State) -> bool {
        matches!(&self.gives, Gives::Fact(id) if !state.facts.contains(id))
    }

    /// `ResearchHookService.counts`: whether using a thing is worth it.
    pub fn counts(&self, state: &State) -> bool {
        self.waits(state) || (matches!(self.gives, Gives::Value { .. }) && self.consume > 0)
    }

    /// Whether anything would be different after it.
    pub fn changes(&self, state: &State) -> bool {
        self.waits(state) || matches!(self.gives, Gives::Value { increment, .. } if increment != 0)
    }
}
