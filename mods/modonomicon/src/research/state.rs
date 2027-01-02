//! What one player found out, `PlayerResearchState`, and how that goes on, `ResearchStateManager`.
use super::data::{Data, Effect, Gives, Hook, Needs, Node, Stage};
use crate::json::{self, Read, Value, object};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub facts: BTreeSet<String>,
    pub nodes: BTreeSet<String>,
    pub values: BTreeMap<String, i32>,
    /// 0 is not started, 1 is busy with the first stage.
    pub stages: BTreeMap<String, i32>,
    /// Stages whose effects were given, once and for all.
    pub granted: BTreeSet<String>,
}

impl State {
    /// With the names of the original's saved file.
    pub fn to_json(&self) -> Value {
        serde_json::json!({
            "facts": self.facts,
            "unlocked_nodes": self.nodes,
            "values": self.values,
            "node_stages": self.stages,
            "granted_effect_stages": self.granted,
        })
    }

    pub fn from_json(value: &Value) -> json::Result<State> {
        let json = object(value);
        let set = |name: &str| -> json::Result<BTreeSet<String>> {
            json::list(json, name)?.iter().map(|id| json::Id::read(name, id).map(|id| id.0)).collect()
        };
        let map = |name: &str| -> json::Result<BTreeMap<String, i32>> {
            let Some(all) = json.get(name) else { return Ok(BTreeMap::new()) };
            object(all).iter().map(|(id, number)| Ok((crate::ids::parse(id)?, i32::read(name, number)?))).collect()
        };
        let mut granted = set("granted_effect_stages")?;
        granted.extend(set("rewarded_stages")?);
        Ok(State {
            facts: set("facts")?,
            nodes: set("unlocked_nodes")?,
            values: map("values")?,
            stages: map("node_stages")?,
            granted,
        })
    }

    pub fn value(&self, id: &str) -> i32 {
        self.values.get(id).copied().unwrap_or(0)
    }

    pub fn stage_index(&self, node: &str) -> i32 {
        self.stages.get(node).copied().unwrap_or(0)
    }

    pub fn completed(&self, node: &str) -> usize {
        (self.stage_index(node) - 1).max(0) as usize
    }

    pub fn meets(&self, needs: &Needs) -> bool {
        needs.facts.iter().all(|fact| self.facts.contains(fact))
            && needs.values.iter().all(|value| self.value(&value.value) >= value.threshold)
    }

    /// `isStageCompleted`. None when there is no such stage in that node.
    pub fn stage_done(&self, data: &Data, node: &str, stage: &str) -> Option<bool> {
        let (owner, at) = data.stages.get(stage).filter(|place| place.0 == node)?;
        Some(self.completed(owner) > *at)
    }

    fn stage_now<'a>(&self, node: &'a Node) -> Option<&'a Stage> {
        node.stages.get(self.completed(&node.id))
    }

    /// `readyManualStage`: the stage that only waits for the player's own click.
    pub fn ready<'a>(&self, data: &'a Data, node: &str) -> Option<&'a Stage> {
        let node = data.node(node).filter(|node| self.nodes.contains(&node.id))?;
        self.stage_now(node).filter(|stage| stage.manual.is_some() && self.meets(&stage.needs))
    }

    /// `setNodeStage`: the effects of stages that are open again can be given again.
    pub fn set_stage(&mut self, data: &Data, node: &str, index: i32) {
        self.stages.insert(node.to_owned(), index);
        if let Some(node) = data.node(node) {
            for stage in node.stages.iter().skip(self.completed(&node.id)) {
                self.granted.remove(&stage.id);
            }
        }
    }
}

/// `ResearchToastTrigger`: what a player hears about.
#[derive(Clone, Debug, PartialEq)]
pub enum News {
    Fact(String),
    Value { id: String, now: i32 },
    Node(String),
    Stage(String),
}

/// `applyStateChange`: one change, and everything that follows from it.
pub struct Change<'a> {
    pub data: &'a Data,
    pub state: State,
    pub news: Vec<News>,
    /// What the game still has to do for the player.
    pub acts: Vec<Effect>,
    pub changed: bool,
    has_function: &'a dyn Fn(&str) -> bool,
}

impl<'a> Change<'a> {
    pub fn new(data: &'a Data, state: State, has_function: &'a dyn Fn(&str) -> bool) -> Change<'a> {
        Change { data, state, news: Vec::new(), acts: Vec::new(), changed: false, has_function }
    }

    pub fn grant_fact(&mut self, id: &str) -> bool {
        let new = self.state.facts.insert(id.to_owned());
        if new && self.data.facts.get(id).is_some_and(|fact| fact.toast.is_some()) {
            self.news.push(News::Fact(id.to_owned()));
        }
        self.changed |= new;
        new
    }

    pub fn add_value(&mut self, id: &str, amount: i32) -> bool {
        let before = self.state.value(id);
        let now = before.wrapping_add(amount);
        self.state.values.insert(id.to_owned(), now);
        if now == before {
            return false;
        }
        if self.data.values.get(id).is_some_and(|value| value.toast.is_some()) {
            self.news.push(News::Value { id: id.to_owned(), now });
        }
        self.changed = true;
        true
    }

    pub fn give(&mut self, hook: &Hook) {
        match &hook.gives {
            Gives::Fact(id) => self.grant_fact(id),
            Gives::Value { id, increment } => self.add_value(id, *increment),
        };
    }

    pub fn effect(&mut self, effect: &Effect) -> bool {
        match effect {
            Effect::GrantFact(id) => return self.grant_fact(id),
            Effect::AddValue { value, amount } => return self.add_value(value, *amount),
            Effect::Function(id) if !(self.has_function)(id) => {
                crate::log::warn(&format!("Research effect references unknown function '{id}'"));
                return false;
            }
            _ => self.acts.push(effect.clone()),
        }
        self.changed = true;
        true
    }

    fn complete(&mut self, node: &str, stage: &Stage) {
        self.state.stages.insert(node.to_owned(), self.state.stage_index(node) + 1);
        if stage.toast.is_some() {
            self.news.push(News::Stage(stage.id.clone()));
        }
        if !stage.effects.is_empty() && self.state.granted.insert(stage.id.clone()) {
            for effect in &stage.effects {
                self.effect(effect);
            }
        }
        self.changed = true;
    }

    fn advance(&mut self, node: &Node) -> bool {
        let mut changed = false;
        while let Some(stage) = self.state.stage_now(node) {
            if stage.manual.is_some() || !self.state.meets(&stage.needs) {
                break;
            }
            self.complete(&node.id, stage);
            changed = true;
        }
        changed
    }

    /// `completeManualStage`.
    pub fn complete_manual(&mut self, node: &str, stage: &Stage) {
        self.complete(node, stage);
        if let Some(node) = self.data.node(node) {
            self.advance(node);
        }
    }

    fn pass(&mut self) -> bool {
        let mut changed = false;
        let data = self.data;
        for node in &data.nodes {
            let done = |(node, stage): &(String, String)| self.state.stage_done(data, node, stage) == Some(true);
            if !self.state.meets(&node.needs) || !node.needs_stages.iter().all(done) {
                continue;
            }
            if self.state.nodes.insert(node.id.clone()) {
                if node.toast.is_some() {
                    self.news.push(News::Node(node.id.clone()));
                }
                changed = true;
            }
            if self.state.stage_index(&node.id) == 0 {
                self.state.stages.insert(node.id.clone(), 1);
                changed = true;
            }
            changed |= self.advance(node);
        }
        changed
    }

    /// `reevaluate`: until nothing opens any more.
    pub fn reevaluate(&mut self) {
        while self.pass() {
            self.changed = true;
        }
    }
}
