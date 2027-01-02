//! The kinds of slots, and which entity has which: `CuriosSlotResources`, `SlotData`, `EntitiesData` and `SlotType`.
//!
//! They come from three places, in this order: the files `data/*/curios/slots/`, the setting `slots`, and the files
//! `data/*/curios/entities/`.
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, LazyLock, RwLock};

use mod_api::Identifier;
use mod_api::serde_json::{Map, Value};

pub const PLAYER_LIKE: &str = "curios:player_like";
pub const GENERIC_ICON: &str = "curios:textures/gui/generic_icon.png";
/// The slot that takes nearly everything.
pub const CURIO: &str = "curio";
/// `CuriosSlotTypes.Preset`.
pub const PRESETS: [&str; 11] =
    ["back", "belt", "body", "bracelet", "charm", CURIO, "feet", "hands", "head", "necklace", "ring"];

/// What happens to what is worn when its wearer dies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, mod_api::PayloadCodec)]
pub enum DropRule {
    #[default]
    Default,
    AlwaysDrop,
    AlwaysKeep,
    Destroy,
}

impl DropRule {
    pub const ALL: [Self; 4] = [Self::Default, Self::AlwaysDrop, Self::AlwaysKeep, Self::Destroy];

    pub fn name(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::AlwaysDrop => "always_drop",
            Self::AlwaysKeep => "always_keep",
            Self::Destroy => "destroy",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|rule| rule.name() == name)
    }
}

/// `ISlotType`: one kind of slot.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SlotType {
    pub id: String,
    pub order: i32,
    pub size: i32,
    /// Whether it shows in the window.
    pub native_gui: bool,
    pub cosmetic: bool,
    pub icon: String,
    pub drop_rule: DropRule,
    pub render_toggle: bool,
    /// The names of the rules that say what fits. One that says yes is enough.
    pub validators: BTreeSet<String>,
    /// The kinds of entities that a slot's own file names. Which entity has the slot is in `Slots::of`.
    pub entities: BTreeSet<String>,
}

impl SlotType {
    /// `ISlotType.compareTo`: the order they have everywhere.
    pub fn compare(&self, other: &Self) -> Ordering {
        self.order.cmp(&other.order).then_with(|| java_order(&self.id, &other.id))
    }
}

/// `String.compareTo`: by UTF-16.
pub fn java_order(one: &str, other: &str) -> Ordering {
    one.encode_utf16().cmp(other.encode_utf16())
}

/// Which kinds of entities there are, and which are in a tag.
pub struct Kinds<'a> {
    pub all: &'a [String],
    pub in_tag: &'a dyn Fn(&str, &str) -> bool,
}

impl Kinds<'_> {
    fn tagged(&self, tag: &str) -> impl Iterator<Item = &String> {
        self.all.iter().filter(move |kind| (self.in_tag)(kind, tag))
    }

    /// `getEntitiesFromEither`: names nobody knows are left out.
    fn named(&self, entries: &[Which]) -> Vec<String> {
        let mut found = Vec::new();
        for entry in entries {
            match entry {
                Which::Kind(name) => found.extend(self.all.iter().find(|kind| *kind == name).cloned()),
                Which::Tag(tag) => found.extend(self.tagged(tag).cloned()),
            }
        }
        found
    }
}

/// One kind of entity, or a tag of them.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Which {
    Kind(String),
    Tag(String),
}

/// `ISlotData.Entry`: what one file, or one line of the setting, says about a slot.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Entry {
    replace: bool,
    id: Option<String>,
    order: Option<i32>,
    size: Option<i32>,
    operation: Option<String>,
    native_gui: Option<bool>,
    cosmetic: Option<bool>,
    icon: Option<String>,
    drop_rule: Option<DropRule>,
    render_toggle: Option<bool>,
    validators: Option<Vec<String>>,
    entities: Option<Vec<Which>>,
}

/// A value that can't be read makes the whole file count for nothing, without a word.
struct Wrong;
type Read<T> = Result<T, Wrong>;

fn identifier(text: &str) -> Read<String> {
    Identifier::parse(text).map(|id| id.to_string()).map_err(|_| Wrong)
}

fn field<'a>(object: &'a Map<String, Value>, name: &str) -> Option<&'a Value> {
    object.get(name).filter(|value| !value.is_null())
}

fn optional<T>(object: &Map<String, Value>, name: &str, read: impl Fn(&Value) -> Read<T>) -> Read<Option<T>> {
    field(object, name).map(read).transpose()
}

fn boolean(value: &Value) -> Read<bool> {
    value.as_bool().ok_or(Wrong)
}

fn text(value: &Value) -> Read<String> {
    value.as_str().map(str::to_owned).ok_or(Wrong)
}

fn name(value: &Value) -> Read<String> {
    identifier(value.as_str().ok_or(Wrong)?)
}

/// Any number, cut off to a whole one: `Number.intValue`.
fn whole(value: &Value) -> Read<i32> {
    let Value::Number(number) = value else { return Err(Wrong) };
    Ok(number.as_i64().unwrap_or_else(|| number.as_f64().unwrap_or(0.0) as i64) as i32)
}

fn list<T>(value: &Value, read: impl Fn(&Value) -> Read<T>) -> Read<Vec<T>> {
    value.as_array().ok_or(Wrong)?.iter().map(read).collect()
}

fn which(value: &Value) -> Read<Which> {
    let text = value.as_str().ok_or(Wrong)?;
    match text.strip_prefix('#') {
        Some(tag) => identifier(tag).map(Which::Tag),
        None => identifier(text).map(Which::Kind),
    }
}

impl Entry {
    fn read(value: &Value) -> Read<Self> {
        let object = value.as_object().ok_or(Wrong)?;
        Ok(Self {
            replace: optional(object, "replace", boolean)?.unwrap_or(false),
            id: optional(object, "id", text)?,
            order: optional(object, "order", whole)?,
            size: optional(object, "size", whole)?,
            operation: optional(object, "operation", text)?,
            native_gui: optional(object, "use_native_gui", boolean)?,
            cosmetic: optional(object, "add_cosmetic", boolean)?,
            icon: optional(object, "icon", name)?,
            drop_rule: optional(object, "drop_rule", |value| DropRule::named(value.as_str().ok_or(Wrong)?).ok_or(Wrong))?,
            render_toggle: optional(object, "render_toggle", boolean)?,
            validators: optional(object, "validators", |value| list(value, name))?,
            entities: optional(object, "entities", |value| list(value, which))?,
        })
    }
}

/// `SlotType.Builder`: a slot while the files are added up.
#[derive(Clone, Debug, Default)]
struct Builder {
    order: Option<i32>,
    size: Option<i32>,
    more: i32,
    native_gui: Option<bool>,
    cosmetic: Option<bool>,
    icon: Option<String>,
    drop_rule: Option<DropRule>,
    render_toggle: Option<bool>,
    validators: BTreeSet<String>,
    entities: BTreeSet<String>,
}

impl Builder {
    fn apply(&mut self, entry: &Entry, kinds: &Kinds<'_>) {
        let replace = entry.replace;
        fn join<T: Copy>(old: Option<T>, new: Option<T>, replace: bool, both: impl Fn(T, T) -> T) -> Option<T> {
            match (old, new) {
                (Some(old), Some(new)) if !replace => Some(both(old, new)),
                (old, new) => new.or(old),
            }
        }
        self.order = join(self.order, entry.order, replace, i32::min);
        let size = entry.size.unwrap_or(1);
        match entry.operation.as_deref().unwrap_or("set").to_lowercase().as_str() {
            "remove" => self.more = if replace { size.wrapping_neg() } else { self.more.wrapping_sub(size) },
            "add" => self.more = if replace { size } else { self.more.wrapping_add(size) },
            _ => {
                self.size = join(self.size, Some(size), replace, i32::max);
                if replace {
                    self.more = 0;
                }
            }
        }
        self.native_gui = join(self.native_gui, entry.native_gui, replace, |old, new| old && new);
        self.render_toggle = join(self.render_toggle, entry.render_toggle, replace, |old, new| old && new);
        self.cosmetic = join(self.cosmetic, entry.cosmetic, replace, |old, new| old || new);
        self.icon = entry.icon.clone().or(self.icon.take());
        self.drop_rule = entry.drop_rule.or(self.drop_rule);
        match &entry.validators {
            Some(names) => {
                if replace {
                    self.validators.clear();
                }
                self.validators.extend(names.iter().cloned());
            }
            None if !replace => drop(self.validators.insert(crate::rules::TAG.into())),
            None => {}
        }
        match &entry.entities {
            Some(entries) => {
                if replace {
                    self.entities.clear();
                }
                self.entities.extend(kinds.named(entries));
            }
            None if !replace => self.entities.extend(kinds.tagged(PLAYER_LIKE).cloned()),
            None => {}
        }
    }

    fn build(self, id: &str) -> SlotType {
        SlotType {
            id: id.into(),
            order: self.order.unwrap_or(1000),
            size: self.size.unwrap_or(1).wrapping_add(self.more).max(0),
            native_gui: self.native_gui.unwrap_or(true),
            cosmetic: self.cosmetic.unwrap_or(false),
            icon: self.icon.unwrap_or_else(|| GENERIC_ICON.into()),
            drop_rule: self.drop_rule.unwrap_or_default(),
            render_toggle: self.render_toggle.unwrap_or(true),
            validators: self.validators,
            entities: self.entities,
        }
    }
}

/// Why the setting `slots` doesn't count.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// The original writes this in its log and goes on.
    Told(String),
    /// The original stops with an error that nobody catches.
    Stops(String),
}

/// `fromConfig`: every line of the setting, as `id=ring;size=2`.
fn from_setting(
    lines: &[String], building: &mut BTreeMap<String, Builder>, kinds: &Kinds<'_>,
) -> Result<BTreeSet<String>, Trouble> {
    let mut read = Vec::new();
    for line in lines {
        let mut values = BTreeMap::new();
        for token in line.split(';').filter(|token| !token.is_empty()) {
            // Java leaves out what is empty at the end.
            let mut parts: Vec<&str> = token.split('=').collect();
            while parts.last().is_some_and(|part| part.is_empty()) {
                parts.pop();
            }
            let [key, value, ..] = parts[..] else {
                return Err(Trouble::Stops(format!("the setting slots has \"{token}\", which has no value")));
            };
            values.insert(key.to_owned(), value.to_owned());
        }
        if !values.contains_key("id") {
            return Err(Trouble::Told(format!("Cannot load config entry {line} due to missing id field")));
        }
        read.push(values);
    }
    let mut ids = BTreeSet::new();
    for values in read {
        let number = |key: &str| {
            let value = values.get(key).map(|text| text.parse::<i32>().map_err(|_| Trouble::Told(format!("For input string: \"{text}\""))));
            value.transpose()
        };
        let boolean = |key: &str| values.get(key).map(|text| text.eq_ignore_ascii_case("true"));
        let id = &values["id"];
        let entry = Entry {
            replace: true,
            id: Some(id.clone()),
            order: number("order")?,
            size: number("size")?,
            operation: values.get("operation").cloned(),
            native_gui: boolean("use_native_gui"),
            cosmetic: boolean("add_cosmetic"),
            icon: match values.get("icon") {
                Some(text) => Some(identifier(text).map_err(|_| {
                    Trouble::Stops(format!("the setting slots has the icon \"{text}\", which can't be a name"))
                })?),
                None => None,
            },
            drop_rule: values.get("drop_rule").map(|text| {
                DropRule::ALL.into_iter().find(|rule| rule.name().eq_ignore_ascii_case(text)).unwrap_or_default()
            }),
            render_toggle: boolean("toggle_render"),
            validators: None,
            entities: None,
        };
        building.entry(id.clone()).or_default().apply(&entry, kinds);
        ids.insert(id.clone());
    }
    Ok(ids)
}

/// Everything that was read: `CuriosSlotResources`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Slots {
    pub types: BTreeMap<String, Arc<SlotType>>,
    /// The slots of each kind of entity.
    pub entities: BTreeMap<String, BTreeSet<String>>,
    /// Which mods a slot comes from, or `config`.
    pub mods: BTreeMap<String, BTreeSet<String>>,
    pub from_setting: BTreeSet<String>,
}

/// The files of `curios`, in the order they count: this mod's own first, then by path and by who made them.
pub fn in_order(files: &mut [(Identifier, Value)]) {
    files.sort_by(|(one, _), (other, _)| {
        let foreign = |id: &Identifier| id.namespace() != crate::ID;
        foreign(one)
            .cmp(&foreign(other))
            .then_with(|| java_order(one.path(), other.path()))
            .then_with(|| java_order(one.namespace(), other.namespace()))
    });
}

impl Slots {
    /// `populateData`. `files` are named without `curios/` and `.json`, and in order.
    pub fn read(files: &[(Identifier, Value)], setting: &[String], kinds: &Kinds<'_>) -> (Self, Vec<Trouble>) {
        let mut building = BTreeMap::<String, Builder>::new();
        let mut slots = Self::default();
        let mut troubles = Vec::new();
        for (file, value) in files.iter().filter(|(file, _)| file.path().starts_with("slots")) {
            // The original cuts off six letters and a slash, whatever they are.
            let Some(id) = file.path().get("slots/".len()..) else {
                troubles.push(Trouble::Stops(format!("the file {file} isn't in a folder slots")));
                continue;
            };
            let Ok(entry) = Entry::read(value) else { continue };
            for kind in entry.entities.iter().flat_map(|entries| kinds.named(entries)) {
                slots.entities.entry(kind).or_default().insert(id.into());
            }
            building.entry(id.into()).or_default().apply(&entry, kinds);
            slots.mods.entry(id.into()).or_default().insert(file.namespace().into());
        }
        match from_setting(setting, &mut building, kinds) {
            Ok(ids) => {
                for id in &ids {
                    slots.mods.entry(id.clone()).or_default().insert("config".into());
                    for kind in kinds.tagged(PLAYER_LIKE) {
                        slots.entities.entry(kind.clone()).or_default().insert(id.clone());
                    }
                }
                slots.from_setting = ids;
            }
            Err(trouble) => troubles.push(trouble),
        }
        for (file, value) in files.iter().filter(|(file, _)| file.path().starts_with("entities")) {
            if let Ok((replace, entities, named)) = entities_file(value) {
                for kind in kinds.named(&entities) {
                    if replace && !slots.entities.contains_key(&kind) {
                        if named.iter().any(|(create, entry)| {
                            entry.id.as_ref().is_some_and(|id| !id.is_empty() && (*create || building.contains_key(id)))
                        }) {
                            troubles.push(Trouble::Stops(format!("the file {file} replaces the slots of {kind}, which had none")));
                        }
                    } else if replace {
                        slots.entities.insert(kind.clone(), BTreeSet::new());
                    }
                    let own = slots.entities.entry(kind).or_default();
                    for (create, entry) in &named {
                        let Some(id) = entry.id.as_ref().filter(|id| !id.is_empty()) else { continue };
                        if *create && !building.contains_key(id) {
                            building.entry(id.clone()).or_default().apply(entry, kinds);
                        }
                        if building.contains_key(id) {
                            own.insert(id.clone());
                        }
                    }
                }
            }
            slots.mods.entry(file.path().into()).or_default().insert(file.namespace().into());
        }
        slots.types = building.into_iter().map(|(id, builder)| (id.clone(), Arc::new(builder.build(&id)))).collect();
        (slots, troubles)
    }

    pub fn get(&self, id: &str) -> Option<&Arc<SlotType>> {
        self.types.get(id)
    }

    /// The slots that this kind of entity has, in the order they show.
    pub fn of(&self, kind: &str) -> Vec<Arc<SlotType>> {
        let ids = self.entities.get(kind).into_iter().flatten();
        let mut found: Vec<_> = ids.filter_map(|id| self.types.get(id).cloned()).collect();
        found.sort_by(|one, other| one.compare(other));
        found
    }

    /// Whether anything can be worn by this kind of entity.
    pub fn has_any(&self, kind: &str) -> bool {
        self.entities.get(kind).is_some_and(|ids| ids.iter().any(|id| self.types.contains_key(id)))
    }
}

/// `IEntitiesData.Entry`: whether it replaces, which entities, and each slot with whether it's made when it's not there.
type EntitiesFile = (bool, Vec<Which>, Vec<(bool, Entry)>);

fn entities_file(value: &Value) -> Read<EntitiesFile> {
    let object = value.as_object().ok_or(Wrong)?;
    let slot = |value: &Value| {
        if let Some(id) = value.as_str() {
            return Ok((true, Entry { id: Some(id.into()), ..Entry::default() }));
        }
        let object = value.as_object().ok_or(Wrong)?;
        let create = optional(object, "create", boolean)?.unwrap_or(true);
        Ok((create, Entry::read(field(object, "slot").ok_or(Wrong)?)?))
    };
    Ok((
        optional(object, "replace", boolean)?.unwrap_or(false),
        list(field(object, "entities").ok_or(Wrong)?, which)?,
        list(field(object, "slots").ok_or(Wrong)?, slot)?,
    ))
}

/// What the server read, and what a player's own game was told. In single player both are there.
static SERVER: LazyLock<RwLock<Arc<Slots>>> = LazyLock::new(Default::default);
static CLIENT: LazyLock<RwLock<Arc<Slots>>> = LazyLock::new(Default::default);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Server,
    Client,
}

pub fn on(side: Side) -> Arc<Slots> {
    match side {
        Side::Server => SERVER.read().unwrap_or_else(|broken| broken.into_inner()).clone(),
        Side::Client => CLIENT.read().unwrap_or_else(|broken| broken.into_inner()).clone(),
    }
}

pub fn set(side: Side, slots: Slots) {
    match side {
        Side::Server => *SERVER.write().unwrap_or_else(|broken| broken.into_inner()) = Arc::new(slots),
        Side::Client => *CLIENT.write().unwrap_or_else(|broken| broken.into_inner()) = Arc::new(slots),
    }
}

#[cfg(test)]
#[path = "slots_tests.rs"]
mod tests;
