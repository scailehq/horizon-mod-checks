//! What still has to be found out for an entry, as rows of things to do: `ScholarshipRows` and the presenters.
use super::room::word;
use crate::i18n;
use crate::ids::{self, own};
use crate::items::Matcher;
use crate::log;
use crate::model::{Book, Icon};
use crate::research::cost::{Cost, Purse, plan};
use crate::research::data::{Action, AtLeast, Data, Display, Effect, Gives, Hook, Node, Stage, Trigger};
use crate::research::state::State;
use crate::research::tooltip::{Line, When};
use mod_api::{ItemStack, Text};
use std::collections::HashSet;
use std::sync::{Arc, Mutex};

/// `ScholarshipIcon`.
#[derive(Clone, Debug, PartialEq)]
pub enum Pictured {
    Stack(ItemStack),
    Icon(Icon),
}

impl Pictured {
    fn stack(stack: Option<&ItemStack>) -> Pictured {
        match stack {
            Some(stack) => {
                let mut one = stack.clone();
                let _ = one.set_count(1);
                Pictured::Stack(one)
            }
            // Nothing to see, as an empty stack.
            None => Pictured::Icon(Icon::Item(None)),
        }
    }

    fn own(name: &str) -> Pictured {
        let file = own(&format!("textures/gui/sprites/modonomicon/scholarship/{name}.png"));
        Pictured::Icon(Icon::Picture { file, size: [16, 16] })
    }

    fn generic() -> Pictured {
        Pictured::own("groups/research")
    }
}

/// `ScholarshipRowAction`.
#[derive(Clone, Debug, PartialEq)]
pub enum Does {
    Perform { node: String, fact: String, action: Action },
    Open { book: String, entry: String },
}

/// `ScholarshipRowGrant`.
#[derive(Clone, Debug, PartialEq)]
pub enum Grant {
    Fact(String),
    Value(String, i32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub group: String,
    pub icons: Vec<Pictured>,
    pub title: Text,
    details: Vec<Text>,
    pub met: bool,
    /// How much of how many.
    pub progress: Option<[i32; 2]>,
    missing: Option<Text>,
    pub does: Option<Does>,
    pub grant: Option<Grant>,
    pub tooltip: Option<Vec<Line>>,
}

impl Row {
    fn new(icon: Pictured, title: Text) -> Row {
        Row {
            group: String::new(),
            icons: vec![icon],
            title,
            details: Vec::new(),
            met: false,
            progress: None,
            missing: None,
            does: None,
            grant: None,
            tooltip: None,
        }
    }

    fn missing(self, key: &str) -> Row {
        Row { missing: Some(word(key)), ..self }
    }
}

/// `ManualStage`: one that the player finishes with a button.
#[derive(Clone, Debug, PartialEq)]
pub struct Manual {
    pub node: String,
    pub stage: usize,
    pub cost: Vec<Cost>,
    pub ready: bool,
}

/// `StageLine`.
#[derive(Clone, Debug, PartialEq)]
pub struct StageLine {
    pub index: usize,
    pub total: usize,
    /// The furthest one that can be looked at.
    pub last: usize,
    pub navigable: bool,
    pub title: Text,
    pub description: Option<Text>,
    pub manual: Option<Manual>,
    pub next: bool,
}

/// `ScholarshipBlock`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Block {
    pub title: Text,
    pub rows: Vec<Row>,
    pub complete: bool,
    pub description: Option<Text>,
    pub stage: Option<StageLine>,
}

impl Block {
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty() && !self.complete && self.stage.is_none()
    }
}

/// What the player's game knows of an advancement.
pub type Advancement = (Text, ItemStack);

/// Everything that the rows are made of.
pub struct Study<'a> {
    pub data: &'a Data,
    pub state: &'a State,
    pub books: &'a [Arc<Book>],
    pub purse: &'a Purse<'a>,
    pub name: &'a dyn Fn(&ItemStack) -> Text,
    pub has_text: &'a dyn Fn(&str) -> bool,
    pub advancement: &'a dyn Fn(&str) -> Option<Advancement>,
    /// Whether the player may give themselves what is missing.
    pub may_grant: bool,
}

pub fn painted(mut text: Text, color: &str) -> Text {
    text.style.color = Some(color.to_owned());
    text
}

fn slanted(text: Text, color: &str) -> Text {
    let mut text = painted(text, color);
    text.style.italic = Some(true);
    text
}

fn say(key: &str, arguments: Vec<Text>) -> Text {
    Text::translate(key.to_owned(), arguments)
}

fn number(number: i32) -> Text {
    Text::literal(number.to_string())
}

/// Groups that nobody knows, each told once.
static UNKNOWN: Mutex<Option<HashSet<String>>> = Mutex::new(None);

/// Which stage is shown, `StageSlot`.
struct Shown<'a> {
    node: &'a Node,
    index: usize,
    last: usize,
    done: bool,
    active: bool,
    /// Whether its actions can be done here.
    acts: bool,
    navigable: bool,
    complete: bool,
    next: bool,
}

impl Study<'_> {
    fn group(&self, id: &str) -> String {
        if self.data.group(id).is_some() {
            return id.to_owned();
        }
        let other = own("research");
        let mut unknown = UNKNOWN.lock().unwrap_or_else(|broken| broken.into_inner());
        if unknown.get_or_insert_default().insert(id.to_owned()) {
            log::warn(&format!("Unknown research group '{id}', using '{other}' instead"));
        }
        other
    }

    fn translated(&self, kind: &str, id: &str) -> Option<Text> {
        let key = ids::description(kind, id);
        (self.has_text)(&key).then(|| word(&key))
    }

    // Hooks: what a player does to find something out.

    fn item(&self, title: &str, missing: &str, item: &Matcher) -> Row {
        Row::new(Pictured::stack(item.shown()), say(title, vec![item.name(self.name)])).missing(missing)
    }

    fn hook(&self, hook: &Hook) -> Row {
        let row = match &hook.trigger {
            Trigger::ItemCrafted(item) => {
                self.item(i18n::SCHOLARSHIP_CRAFT_ITEM, i18n::SCHOLARSHIP_NOT_MET_CRAFT, item)
            }
            Trigger::ItemAcquired(item) => {
                self.item(i18n::SCHOLARSHIP_OBTAIN_ITEM, i18n::SCHOLARSHIP_NOT_MET_OBTAIN, item)
            }
            Trigger::ItemUsed(item) => self.item(i18n::SCHOLARSHIP_USE_ITEM, i18n::SCHOLARSHIP_NOT_USED, item),
            Trigger::EntryViewedOnce(id) => match self.entry(id) {
                Some((book, entry)) => {
                    let title = say(i18n::SCHOLARSHIP_READ_ENTRY, vec![word(&entry.name)]);
                    let mut row = Row::new(Pictured::Icon(entry.icon.clone()), title);
                    row.does = Some(Does::Open { book: book.id.clone(), entry: id.clone() });
                    row
                }
                None => Row::new(Pictured::own("icons/trigger_entry_viewed"), Text::literal(id.clone())),
            },
            Trigger::Advancement(id) => match (self.advancement)(id) {
                Some((title, icon)) => Row::new(Pictured::stack(Some(&icon)), title),
                None => Row::new(Pictured::own("icons/trigger_advancement"), Text::literal(id.clone())),
            },
        };
        let group = self.data.group_of(hook.trigger.kind()).map(|group| group.id.clone());
        Row { group: group.unwrap_or_else(|| self.group(&own("research"))), ..row }
    }

    fn entry(&self, id: &str) -> Option<(&Book, &crate::model::Entry)> {
        self.books.iter().find_map(|book| book.entry(id).map(|entry| (&**book, &**entry)))
    }

    fn hooks(&self, gives: impl Fn(&Gives) -> bool) -> Vec<&Hook> {
        self.data.hooks.iter().filter(|hook| gives(&hook.gives)).collect()
    }

    // Rows.

    fn group_for(&self, display: &Display, hook: Option<&Row>, other: &str) -> String {
        match (&display.group, hook) {
            (Some(group), _) => self.group(group),
            (None, Some(row)) => row.group.clone(),
            _ => self.group(&own(other)),
        }
    }

    fn icons(display: &Display, hooks: &[Row], other: Pictured) -> Vec<Pictured> {
        if let Some(icon) = &display.icon {
            return vec![Pictured::Icon(icon.clone())];
        }
        let icons: Vec<Pictured> = hooks.iter().flat_map(|row| row.icons.iter().cloned()).collect();
        if icons.is_empty() { vec![other] } else { icons }
    }

    fn description(display: &Display) -> Vec<Text> {
        display.description.iter().map(|text| painted(text.clone(), "gray")).collect()
    }

    /// `ScholarshipRows.fact`. `node` is where its action can be done.
    fn fact(&self, id: &str, forced: bool, node: Option<&str>, active: bool, other: Pictured) -> Row {
        let nothing = Display::default();
        let display = self.data.facts.get(id).map_or(&nothing, |fact| &fact.display);
        let hooks = self.hooks(|gives| matches!(gives, Gives::Fact(fact) if fact == id));
        let hooks: Vec<Row> = hooks.into_iter().map(|hook| self.hook(hook)).collect();
        let first = hooks.first();
        let title = display.title.clone().or_else(|| self.translated(i18n::FACT_PREFIX, id));
        let title = title.or_else(|| first.map(|row| row.title.clone()));
        let met = forced || self.state.facts.contains(id);
        let mut does = hooks.iter().find_map(|row| row.does.clone());
        if let (Some(node), Some(action)) = (node, &display.action)
            && (action.repeatable || active && !met)
        {
            does = Some(Does::Perform { node: node.to_owned(), fact: id.to_owned(), action: action.clone() });
        }
        Row {
            group: self.group_for(display, first, "research"),
            icons: Study::icons(display, &hooks, other),
            title: title.unwrap_or_else(|| Text::literal(ids::path(id).to_owned())),
            details: Study::description(display),
            met,
            progress: None,
            missing: first.and_then(|row| row.missing.clone()),
            does,
            grant: Some(Grant::Fact(id.to_owned())),
            tooltip: display.tooltip.clone(),
        }
    }

    fn value(&self, needs: &AtLeast, forced: bool) -> Row {
        let (id, most) = (&needs.value, needs.threshold);
        let nothing = Display::default();
        let display = self.data.values.get(id).map_or(&nothing, |value| &value.display);
        let hooks = self.hooks(|gives| matches!(gives, Gives::Value { id: value, .. } if value == id));
        let viewed = hooks.iter().find_map(|hook| match &hook.trigger {
            Trigger::EntryViewedOnce(entry) => Some(entry),
            _ => None,
        });
        let hooks: Vec<Row> = hooks.iter().map(|hook| self.hook(hook)).collect();
        let now = self.state.value(id);
        let met = forced || now >= most;
        let title = display.title.clone().or_else(|| self.translated(i18n::VALUE_PREFIX, id));
        let mut details = Study::description(display);
        if let Some(entry) = viewed.filter(|_| !met) {
            let name = self.entry(entry).map(|(_, entry)| word(&entry.name));
            let name = name.unwrap_or_else(|| Text::literal(ids::path(entry).to_owned()));
            details.push(painted(say(i18n::SCHOLARSHIP_VIEW_ENTRY_HINT, vec![name]), "gray"));
        }
        Row {
            group: self.group_for(display, hooks.first(), "progress"),
            icons: Study::icons(display, &hooks, Pictured::generic()),
            title: title.unwrap_or_else(|| Text::literal(ids::path(id).to_owned())),
            details,
            met,
            progress: Some([if forced { most } else { now.min(most) }, most]),
            missing: None,
            does: None,
            grant: Some(Grant::Value(id.clone(), most)),
            tooltip: display.tooltip.clone(),
        }
    }

    /// `stageDependency`.
    fn dependency(&self, node: &str, stage: &str) -> Row {
        let nothing = Display::default();
        let display = self.data.node(node).map_or(&nothing, |node| &node.display);
        let literal = |id: &str| Text::literal(ids::path(id).to_owned());
        let name = display.title.clone().or_else(|| self.translated(i18n::NODE_PREFIX, node));
        let stage_name = self.translated(i18n::STAGE_PREFIX, stage).unwrap_or_else(|| literal(stage));
        let title = say(i18n::SCHOLARSHIP_STAGE_TITLE, vec![name.unwrap_or_else(|| literal(node)), stage_name]);
        Row {
            group: self.group(&own("research")),
            icons: Study::icons(display, &[], Pictured::generic()),
            details: Study::description(display),
            met: self.state.stage_done(self.data, node, stage) == Some(true),
            tooltip: display.tooltip.clone(),
            ..Row::new(Pictured::generic(), title)
        }
    }

    fn effect(&self, effect: &Effect) -> Row {
        let effected = |icon: Pictured, what: Text| Row::new(icon, say(i18n::SCHOLARSHIP_EFFECT, vec![what]));
        match effect {
            Effect::GiveItem { stack, .. } => effected(Pictured::stack(Some(stack)), (self.name)(stack)),
            Effect::Experience { amount, levels } => {
                let key = if *levels { i18n::SCHOLARSHIP_EFFECT_LEVELS } else { i18n::SCHOLARSHIP_EFFECT_EXPERIENCE };
                effected(Pictured::own("icons/effect_experience"), say(key, vec![number(*amount)]))
            }
            Effect::GrantFact(id) => {
                let row = self.fact(id, false, None, true, Pictured::own("icons/effect_grant_fact"));
                Row { title: say(i18n::SCHOLARSHIP_EFFECT, vec![row.title.clone()]), ..row }
            }
            Effect::AddValue { value, amount } => {
                let nothing = Display::default();
                let display = self.data.values.get(value).map_or(&nothing, |value| &value.display);
                let icon = display.icon.clone().map(Pictured::Icon);
                let name = display.title.clone().unwrap_or_else(|| Text::literal(ids::path(value).to_owned()));
                let what = say(i18n::SCHOLARSHIP_EFFECT_VALUE, vec![number(*amount), name]);
                effected(icon.unwrap_or_else(|| Pictured::own("icons/effect_add_value")), what)
            }
            Effect::Function(_) => Row::new(Pictured::own("icons/effect_function"), word(i18n::SCHOLARSHIP_EFFECT_SPECIAL)),
        }
    }

    fn cost(&self, cost: &Cost, forced: bool) -> Row {
        let held = |most: i32| if forced { most } else { cost.held(self.purse).min(most) };
        match cost {
            Cost::Item { item, count } => Row {
                group: self.group(&own("items")),
                progress: Some([held(*count), *count]),
                met: held(*count) >= *count,
                ..Row::new(Pictured::stack(item.shown()), item.name(self.name))
            },
            Cost::Durability { item, .. } => Row {
                group: self.group(&own("items")),
                met: forced || cost.held(self.purse) > 0,
                ..Row::new(Pictured::stack(item.shown()), cost.describe(self.name))
                    .missing(i18n::SCHOLARSHIP_COST_NOT_HELD)
            },
            Cost::Levels(amount) => Row {
                group: self.group(&own("progress")),
                progress: Some([held(*amount), *amount]),
                met: held(*amount) >= *amount,
                ..Row::new(Pictured::own("icons/cost_levels"), cost.describe(self.name))
            },
        }
    }

    // Blocks.

    fn unknown(&self, id: &str) -> Block {
        let title = painted(Text::literal(id.to_owned()), "red");
        let row = Row { group: self.group(&own("research")), ..Row::new(Pictured::generic(), title) };
        Block { title: word(i18n::SCHOLARSHIP_NEXT_STEPS), rows: vec![row], ..Block::default() }
    }

    fn stage_title(&self, stage: &Stage, next: bool) -> Text {
        let title = stage.display.title.clone().or_else(|| self.translated(i18n::STAGE_PREFIX, &stage.id));
        match title {
            None => word(i18n::SCHOLARSHIP_NEXT_STEPS),
            Some(title) if next => say(i18n::SCHOLARSHIP_NEXT, vec![title]),
            Some(title) => title,
        }
    }

    /// `ScholarshipRows.research`: `browsed` is the stage that the player went back to.
    pub fn research(&self, node: &str, browsed: Option<usize>) -> Block {
        let Some(node) = self.data.node(node) else { return self.unknown(node) };
        let total = node.stages.len();
        let current = self.state.completed(&node.id).min(total.saturating_sub(1));
        let complete = self.state.stage_index(&node.id) != 0 && self.state.completed(&node.id) >= total;
        let browsed = browsed.filter(|_| total > 0);
        let shown = browsed.map_or(current, |browsed| browsed.min(total - 1));
        let mut leading = Vec::new();
        for (node, stage) in &node.needs_stages {
            leading.push(self.dependency(node, stage));
        }
        for fact in node.needs.facts.iter().filter(|fact| total == 0 || !self.state.facts.contains(*fact)) {
            leading.push(self.fact(fact, false, None, true, Pictured::generic()));
        }
        for value in node.needs.values.iter().filter(|needs| total == 0 || self.state.value(&needs.value) < needs.threshold) {
            leading.push(self.value(value, false));
        }
        if total == 0 {
            return Block { title: word(i18n::SCHOLARSHIP_TITLE), rows: leading, ..Block::default() };
        }
        let done = complete || shown < current;
        let next = !(browsed.is_some() || complete);
        let finished = complete && browsed.is_none();
        let title = match finished {
            true => word(i18n::SCHOLARSHIP_COMPLETE),
            false => self.stage_title(&node.stages[shown], next),
        };
        let slot = Shown {
            node,
            index: shown,
            last: current,
            done,
            active: !done && browsed.is_none(),
            acts: true,
            navigable: true,
            complete: finished,
            next,
        };
        self.block(slot, title, leading)
    }

    /// `ScholarshipRows.stageBlock` of a stage by its name.
    pub fn stage(&self, id: &str) -> Block {
        let place = self.data.stages.get(id);
        let Some((node, index)) = place.and_then(|(node, at)| Some((self.data.node(node)?, *at))) else {
            return self.unknown(id);
        };
        let done = self.state.completed(&node.id) > index;
        let current = !done && self.state.nodes.contains(&node.id) && self.state.completed(&node.id) == index;
        let title = self.stage_title(&node.stages[index], false);
        let slot = Shown {
            node,
            index,
            last: index,
            done,
            active: current,
            acts: done || current,
            navigable: false,
            complete: false,
            next: false,
        };
        self.block(slot, title, Vec::new())
    }

    fn block(&self, slot: Shown<'_>, title: Text, mut rows: Vec<Row>) -> Block {
        let stage = &slot.node.stages[slot.index];
        let node = slot.acts.then_some(slot.node.id.as_str());
        let consumed = painted(word(i18n::SCHOLARSHIP_CONSUMED_ON_COMPLETION), "gold");
        for fact in &stage.needs.facts {
            let mut row = self.fact(fact, slot.done, node, slot.active, Pictured::generic());
            if slot.active && stage.manual.as_ref().is_some_and(|cost| self.is_consumed(fact, cost)) {
                row.details.push(consumed.clone());
            }
            rows.push(row);
        }
        rows.extend(stage.needs.values.iter().map(|value| self.value(value, slot.done)));
        for cost in stage.manual.iter().flatten() {
            rows.push(Row { details: vec![consumed.clone()], ..self.cost(cost, slot.done) });
        }
        for effect in &stage.effects {
            let row = self.effect(effect).missing(i18n::SCHOLARSHIP_EFFECT_PENDING);
            rows.push(Row { group: self.group(&own("effects")), met: slot.done, ..row });
        }
        let manual = stage.manual.as_ref().filter(|_| slot.active).map(|cost| Manual {
            node: slot.node.id.clone(),
            stage: slot.index,
            cost: cost.clone(),
            ready: self.state.meets(&stage.needs),
        });
        let description = Study::description(&stage.display).pop();
        Block {
            title,
            rows,
            complete: slot.complete,
            description: description.clone(),
            stage: Some(StageLine {
                index: slot.index,
                total: slot.node.stages.len(),
                last: slot.last,
                navigable: slot.navigable,
                title: self.stage_title(stage, false),
                description,
                manual,
                next: slot.next,
            }),
        }
    }

    /// `consumedOnCompletion`.
    fn is_consumed(&self, fact: &str, cost: &[Cost]) -> bool {
        self.hooks(|gives| matches!(gives, Gives::Fact(id) if id == fact)).iter().any(|hook| {
            let (Trigger::ItemCrafted(wanted) | Trigger::ItemAcquired(wanted) | Trigger::ItemUsed(wanted)) = &hook.trigger
            else {
                return false;
            };
            cost.iter().any(|cost| {
                matches!(cost, Cost::Item { item, .. } if item.shown().is_some_and(|stack| (self.purse.fits)(wanted, stack)))
            })
        })
    }

    // What the box beside the mouse says.

    /// `unavailableReason`.
    pub fn unavailable(&self, action: &Action) -> Option<Text> {
        action.effects.iter().find_map(|effect| match effect {
            Effect::GiveItem { stack, only_when_absent: true } => {
                let same = |there: &ItemStack| there.same_item(stack) && there.same_components(stack);
                let held = self.purse.slots.iter().flatten().any(same);
                held.then(|| word(i18n::SCHOLARSHIP_ACTION_ALREADY_HELD))
            }
            _ => None,
        })
    }

    pub fn affords(&self, cost: &[Cost]) -> bool {
        plan(cost, self.purse).is_ok()
    }

    /// `costLines`.
    pub fn costs(&self, cost: &[Cost], header: &str) -> Vec<Text> {
        if cost.is_empty() {
            return Vec::new();
        }
        let missing = plan(cost, self.purse).err().unwrap_or_default();
        let mut lines = vec![painted(word(header), "gray")];
        lines.extend(cost.iter().map(|cost| {
            let lacks = missing.iter().any(|one| std::ptr::eq(*one, cost));
            painted(cost.describe(self.name), if lacks { "red" } else { "gray" })
        }));
        lines
    }

    fn not_met(row: &Row, key: Option<&String>) -> Text {
        let left = row.progress.map(|[now, most]| (most - now).max(0));
        match (key, left, &row.missing) {
            (Some(key), left, _) => say(key, vec![left.map_or_else(|| Text::literal(""), number)]),
            (None, Some(left), _) => say(i18n::SCHOLARSHIP_NOT_MET_PROGRESS, vec![number(left)]),
            (None, None, Some(missing)) => missing.clone(),
            _ => word(i18n::SCHOLARSHIP_NOT_MET),
        }
    }

    /// `ScholarshipTooltipPresenterRegistry.present`.
    pub fn tooltip(&self, lines: &[Line], row: &Row, block: &Block, say_text: &dyn Fn(&Text) -> String) -> Vec<Text> {
        let stage = block.stage.as_ref();
        let mut out = Vec::new();
        let key = |key: &Option<String>, other: &str| key.clone().unwrap_or_else(|| other.to_owned());
        for line in lines {
            match line {
                Line::Title => out.push(row.title.clone()),
                Line::Group(own) => {
                    let title = self.data.group(&row.group).map(|group| group.title.clone());
                    let text = match (own, row.progress, title) {
                        (Some(own), progress, title) => {
                            let [now, most] = match progress {
                                Some(progress) => progress.map(number),
                                None => [Text::literal(""), Text::literal("")],
                            };
                            say(own, vec![title.unwrap_or_default(), now, most])
                        }
                        (None, Some(progress), _) => say(i18n::SCHOLARSHIP_PROGRESS, progress.map(number).to_vec()),
                        (None, None, Some(title)) => title,
                        _ => continue,
                    };
                    out.push(painted(text, "gray"));
                }
                Line::Description => out.extend(row.details.iter().cloned()),
                Line::Stage(own) => match stage.filter(|stage| stage.next && !say_text(&stage.title).is_empty()) {
                    Some(stage) => {
                        let text = say(&key(own, i18n::SCHOLARSHIP_NEXT), vec![stage.title.clone()]);
                        out.push(painted(text, "dark_gray"));
                    }
                    None if !say_text(&block.title).is_empty() => out.push(painted(block.title.clone(), "dark_gray")),
                    None => {}
                },
                Line::Status { met, .. } if row.met => out.extend(met.iter().map(|key| slanted(word(key), "green"))),
                Line::Status { not_met, .. } => out.push(slanted(Study::not_met(row, not_met.as_ref()), "red")),
                Line::Hint(own) => {
                    if !row.met {
                        out.push(painted(word(&key(own, i18n::SCHOLARSHIP_NOT_MET_HINT)), "gray"));
                    }
                }
                Line::ActionPerform { key: own, open } => match &row.does {
                    Some(Does::Open { .. }) => {
                        out.push(slanted(word(&key(open, i18n::SCHOLARSHIP_CLICK_TO_OPEN)), "dark_aqua"));
                    }
                    Some(Does::Perform { action, .. }) if action.grants_fact && !row.met => {
                        let text = say(&key(own, i18n::SCHOLARSHIP_ACTION_PERFORM_TITLED), vec![row.title.clone()]);
                        out.push(painted(text, "dark_aqua"));
                    }
                    _ => {}
                },
                Line::ActionEffects => {
                    let Some(Does::Perform { action, .. }) = &row.does else { continue };
                    for effect in &action.effects {
                        let text = match effect {
                            Effect::GiveItem { stack, .. } => {
                                let again = action.repeatable && row.met;
                                let key =
                                    if again { i18n::SCHOLARSHIP_ACTION_TAKE_AGAIN } else { i18n::SCHOLARSHIP_ACTION_TAKE };
                                say(key, vec![(self.name)(stack)])
                            }
                            _ => word(i18n::SCHOLARSHIP_ACTION_PERFORM),
                        };
                        out.push(painted(text, "dark_aqua"));
                    }
                    out.extend(self.unavailable(action).map(|why| painted(why, "gray")));
                }
                Line::Costs(own) => {
                    if let Some(Does::Perform { action, .. }) = &row.does {
                        out.extend(self.costs(&action.cost, &key(own, i18n::SCHOLARSHIP_COSTS)));
                    }
                }
                Line::GrantHint(own) => {
                    if row.grant.is_some() && !row.met && self.may_grant {
                        out.push(slanted(word(&key(own, i18n::SCHOLARSHIP_GRANT_HINT)), "dark_green"));
                    }
                }
                Line::Text { key, when } => {
                    let shown = match when {
                        When::Always => true,
                        When::Met => row.met,
                        When::Unmet => !row.met,
                    };
                    if shown {
                        let stage = stage.map(|stage| stage.title.clone()).unwrap_or_default();
                        out.push(painted(say(key, vec![row.title.clone(), stage]), "gray"));
                    }
                }
            }
        }
        out
    }
}
