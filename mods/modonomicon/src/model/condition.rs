//! When something of a book is there, `BookCondition`.
use super::Known;
use crate::i18n;
use crate::ids::{self, own};
use crate::json::{self, Object, Result, need, object};
use mod_api::Text;

#[derive(Clone, Debug, PartialEq)]
pub struct Condition {
    pub tooltip: Option<Text>,
    pub kind: Kind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    None,
    True,
    False,
    And(Vec<Condition>),
    Or(Vec<Condition>),
    Not(Box<Condition>),
    ModLoaded(String),
    HasVisibleEntries(String),
    NodeUnlocked(String),
    StageCompleted { node: String, stage: String },
}

/// What a condition asks about the player and the book.
pub trait Facts {
    fn book(&self) -> &str;
    fn has_mod(&self, id: &str) -> bool;
    /// None when the book has no such category.
    fn has_visible_entries(&self, category: &str) -> Option<bool>;
    /// Every stage of it is done. None when it doesn't exist.
    fn node_complete(&self, node: &str) -> Option<bool>;
    /// None when no node has such a stage.
    fn stage_complete(&self, node: &str, stage: &str) -> Option<bool>;
    /// Something in the book is wrong.
    fn wrong(&self, message: String);
}

impl Default for Condition {
    fn default() -> Condition {
        Condition { tooltip: None, kind: Kind::None }
    }
}

impl Condition {
    pub fn read(json: &Object, known: &dyn Known) -> Result<Condition> {
        let kind = json::id(json, "type")?;
        let tooltip = json.get("tooltip").map(|text| known.text(text)).transpose()?;
        let children = |what: &str| -> Result<Vec<Condition>> {
            if !json.contains_key("children") {
                return Err("No key children".to_owned());
            }
            let all = json::list(json, "children")?;
            if all.is_empty() {
                return Err(format!("{what}Condition must have at least one child."));
            }
            all.iter().map(|child| Condition::read(object(child), known)).collect()
        };
        let gone = |instead: &str| Err(format!("Book condition type '{kind}' is no longer supported. {instead}"));
        const HOOKS: &str = "Model this research through explicit research hooks and research nodes instead.";
        let kind = match kind.strip_prefix("modonomicon:").unwrap_or(&kind) {
            "none" => Kind::None,
            "true" => Kind::True,
            "false" => Kind::False,
            "and" => Kind::And(children("And")?),
            "or" => Kind::Or(children("Or")?),
            "not" => Kind::Not(Box::new(Condition::read(json::need_object(json, "child")?, known)?)),
            "mod_loaded" => Kind::ModLoaded(need(json, "mod_id")?),
            "category_has_visible_entries" => Kind::HasVisibleEntries(json::id(json, "category_id")?),
            "research_node_unlocked" => Kind::NodeUnlocked(json::strict(json, "node_id")?),
            "research_stage_completed" => {
                Kind::StageCompleted { node: json::strict(json, "node_id")?, stage: json::strict(json, "stage_id")? }
            }
            "entry_read" | "advancement" => return gone(HOOKS),
            "entry_unlocked" => {
                return gone(
                    "Replace it with the authoritative research node for the referenced research milestone.",
                );
            }
            _ => return Err(format!("Unknown book condition type {kind}")),
        };
        Ok(Condition { tooltip, kind })
    }

    pub fn maybe(json: &Object, name: &str, known: &dyn Known) -> Result<Condition> {
        match json.get(name) {
            Some(_) => Condition::read(json::need_object(json, name)?, known),
            None => Ok(Condition::default()),
        }
    }

    pub fn is_none(&self) -> bool {
        self.kind == Kind::None
    }

    /// `test`. An error is what the original throws.
    pub fn test(&self, facts: &dyn Facts) -> Result<bool> {
        Ok(match &self.kind {
            Kind::None | Kind::True => true,
            Kind::False => false,
            Kind::And(all) => {
                for one in all {
                    if !one.test(facts)? {
                        return Ok(false);
                    }
                }
                true
            }
            Kind::Or(all) => {
                for one in all {
                    if one.test(facts)? {
                        return Ok(true);
                    }
                }
                false
            }
            Kind::Not(one) => !one.test(facts)?,
            Kind::ModLoaded(id) => facts.has_mod(id),
            Kind::HasVisibleEntries(category) => facts.has_visible_entries(category).unwrap_or_else(|| {
                let book = facts.book();
                facts.wrong(format!(
                    "Category with id {category} not found in book {book} for BookCategoryHasVisibleEntriesCondition."
                ));
                false
            }),
            Kind::NodeUnlocked(node) => facts.node_complete(node).unwrap_or_else(|| {
                let kind = own("research_node_unlocked");
                let book = facts.book();
                facts.wrong(format!(
                    "Unknown research node '{node}' referenced by book condition '{kind}' in book '{book}'."
                ));
                false
            }),
            Kind::StageCompleted { node, stage } => facts.stage_complete(node, stage).ok_or_else(|| {
                let kind = own("research_stage_completed");
                format!("Unknown stage '{stage}' referenced by book condition '{kind}'.")
            })?,
        })
    }

    pub fn works_while_loading(&self) -> bool {
        match &self.kind {
            Kind::None | Kind::True | Kind::False | Kind::ModLoaded(_) => true,
            Kind::And(all) | Kind::Or(all) => all.iter().all(Condition::works_while_loading),
            Kind::Not(one) => one.works_while_loading(),
            _ => false,
        }
    }

    pub fn test_while_loading(&self, known: &dyn Known) -> bool {
        match &self.kind {
            Kind::False => false,
            Kind::And(all) => all.iter().all(|one| one.test_while_loading(known)),
            Kind::Or(all) => all.iter().any(|one| one.test_while_loading(known)),
            Kind::Not(one) => !one.test_while_loading(known),
            Kind::ModLoaded(id) => known.has_mod(id),
            _ => true,
        }
    }

    /// `getTooltip`. `entry` is whether it belongs to an entry: only then the original makes a text itself. `name` gives
    /// the name of an entry.
    pub fn tooltip(&self, entry: bool, name: &dyn Fn(&str) -> Option<String>) -> Vec<Text> {
        let made = || {
            if !entry {
                return None;
            }
            let word = |text: String| Text::translate(text, Vec::new());
            match &self.kind {
                Kind::HasVisibleEntries(category) => {
                    Some(Text::translate(i18n::CONDITION_CATEGORY_HAS_VISIBLE_ENTRIES, vec![word(name(category)?)]))
                }
                Kind::NodeUnlocked(node) => Some(Text::translate(
                    i18n::CONDITION_RESEARCH_NODE_UNLOCKED,
                    vec![word(ids::description(i18n::NODE_PREFIX, node))],
                )),
                Kind::StageCompleted { node, stage } => Some(Text::translate(
                    i18n::CONDITION_RESEARCH_STAGE_COMPLETED,
                    vec![
                        word(ids::description(i18n::NODE_PREFIX, node)),
                        word(ids::description(i18n::STAGE_PREFIX, stage)),
                    ],
                )),
                _ => None,
            }
        };
        let mut all: Vec<Text> = self.tooltip.clone().or_else(made).into_iter().collect();
        if let Kind::And(children) | Kind::Or(children) = &self.kind {
            all.extend(children.iter().flat_map(|child| child.tooltip(entry, name)));
        }
        all
    }
}
