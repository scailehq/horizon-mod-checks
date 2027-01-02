//! Everything in the list, in its order, and what a search finds of it: `IngredientFilter`.
use super::words::{Index, Kind, split, tokenize};
use crate::api::*;
use crate::config::file::Shared;
use crate::config::sorting::Sorting;
use crate::config::{IngredientSortStage, Search, SearchMode};
use crate::log;
use crate::vanilla::stacks::max_damage;
use mod_api::{AttributeOperation, ClientHost, EquipmentSlot, Identifier, ItemKey, ItemStack, Tag};
use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

/// `toLowercaseWithLocale`: small letters, in the player's language.
pub fn lower(host: &dyn ClientHost, text: &str) -> String {
    // Turkish has an i without a dot.
    if text.contains(['I', 'İ']) && host.client_session().client_language().is_some_and(|language| matches!(language.split('_').next(), Some("tr" | "az"))) {
        return text.replace('I', "ı").replace('İ', "i").to_lowercase();
    }
    text.to_lowercase()
}

/// `ChatFormatting.stripFormatting`: without `§` and the letter behind it.
pub fn strip(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text.chars().peekable();
    while let Some(char) = rest.next() {
        if char == '§' && rest.peek().is_some_and(|code| matches!(code.to_ascii_lowercase(), '0'..='9' | 'a'..='f' | 'k'..='o' | 'r')) {
            rest.next();
        } else {
            out.push(char);
        }
    }
    out
}

/// One thing in the list: `IListElementInfo`.
struct Element {
    ingredient: TypedIngredient,
    /// The first is its name, in small letters. The rest are other names for it.
    names: Vec<String>,
    id: Identifier,
    /// The mod it is of, and the mod that shows it, when that is another one.
    mods: Vec<(String, String)>,
    created: usize,
    sorted: usize,
    /// Its place after the very first sort. What counts as equal in a later one stands in this order.
    first: usize,
    visible: bool,
    texts: [Vec<String>; Kind::ALL.len()],
}

impl Element {
    fn new(cx: &Context, ingredient: TypedIngredient, created: usize, search: &Search) -> Option<Self> {
        let helper = cx.jei.ingredients().helper(&ingredient.ty())?;
        log::guard(
            || format!("Found a broken ingredient {}", cx.jei.ingredients().info(cx.host, &ingredient)),
            || {
                let id = helper.identifier(cx.host, &ingredient);
                let shown = helper.display_mod_id(cx.host, &ingredient);
                let mut mods = vec![id.namespace().to_owned()];
                if shown != mods[0] {
                    mods.push(shown);
                }
                let mods = mods.into_iter().map(|id| (cx.jei.mod_names().name(cx.host, &id), id)).map(|(name, id)| (id, name)).collect();
                let name = lower(cx.host, &strip(&helper.display_name(cx.host, &ingredient)));
                let mut element = Self { ingredient: ingredient.clone(), names: vec![name], id, mods, created, sorted: created, first: created, visible: true, texts: Default::default() };
                element.find_aliases(cx, search);
                element
            },
        )
    }
    fn find_aliases(&mut self, cx: &Context, search: &Search) {
        self.names.truncate(1);
        if search.ingredient_aliases {
            self.names.extend(cx.jei.ingredients().aliases(cx.host, &self.ingredient).iter().map(|alias| lower(cx.host, alias)));
        }
    }

    /// What a search of this kind looks in.
    fn texts_of(&self, cx: &Context, kind: Kind, search: &Search, tabs: &Tabs) -> Vec<String> {
        let helper = cx.jei.ingredients().helper(&self.ingredient.ty());
        let Some(helper) = helper else { return Vec::new() };
        let texts: BTreeSet<String> = match kind {
            Kind::Name => return self.names.clone(),
            Kind::Mod => self.mod_words(cx, search),
            Kind::Tag => helper.tags(cx.host, &self.ingredient).iter().map(|tag| tag.path().to_owned()).collect(),
            Kind::Tooltip => self.tooltip(cx, search),
            Kind::CreativeTab => self.ingredient.item().map(|stack| tabs.names(stack)).unwrap_or_default(),
            Kind::Color => {
                let names = &crate::config::colors().colors.search_colors;
                helper.colors(cx.host, &self.ingredient).into_iter().map(|color| lower(cx.host, &crate::color::closest_name(names, color))).collect()
            }
            Kind::Identifier => return vec![self.id.to_string()],
        };
        texts.into_iter().collect()
    }
    /// `getModNames`.
    fn mod_words(&self, cx: &Context, search: &Search) -> BTreeSet<String> {
        let mut words: Vec<String> = self.mods.iter().map(|(_, name)| name.clone()).collect();
        for (id, name) in &self.mods {
            if search.mod_ids {
                words.push(id.clone());
            }
            if search.mod_aliases {
                words.extend(cx.jei.mod_names().aliases(id));
            }
            if search.short_mod_names {
                words.extend(short_names(name));
            }
        }
        words.iter().map(|word| word.to_lowercase().split(java_space).collect()).collect()
    }
    /// `getTooltipStrings`: its lines, without what is found another way already.
    fn tooltip(&self, cx: &Context, search: &Search) -> BTreeSet<String> {
        let lines = cx.jei.ingredients().tooltip_for_search(cx.host, &self.ingredient, search.advanced_tooltips);
        let mut texts: BTreeSet<String> = lines.iter().map(|line| lower(cx.host, &strip(&string_of(cx.host, line))).trim().to_owned()).filter(|line| !line.is_empty()).collect();
        for known in [&self.names[0], &self.mods[0].1.to_lowercase(), &self.mods[0].0, self.id.path()] {
            texts.remove(known);
        }
        texts
    }
}

/// `\s` in Java's patterns.
fn java_space(char: char) -> bool {
    matches!(char, ' ' | '\t' | '\n' | '\x0B' | '\x0C' | '\r')
}

/// `getShortModNames`: the first letter of each part of the name, and the first two.
fn short_names(name: &str) -> Vec<String> {
    let mut words: Vec<String> = vec![String::new()];
    let mut spaces = false;
    for (at, char) in name.chars().enumerate() {
        if java_space(char) {
            spaces = true;
            continue;
        }
        // Java's split starts no empty word at the very front, except behind spaces.
        if spaces || (at > 0 && matches!(char, 'A'..='Z' | '_' | '-')) {
            words.push(String::new());
        }
        spaces = false;
        if let Some(word) = words.last_mut() {
            word.push(char);
        }
    }
    if words.len() <= 1 {
        return Vec::new();
    }
    [1, 2].map(|count| words.iter().flat_map(|word| word.chars().take(count)).collect()).into()
}

/// Which creative tabs show an item, by name.
#[derive(Default)]
struct Tabs(HashMap<ItemKey, Vec<(ItemStack, String)>>);

impl Tabs {
    fn new(host: &dyn ClientHost) -> Self {
        let mut tabs = Self::default();
        for tab in crate::ingredients::item_list::category_tabs(host) {
            let name = lower(host, &strip(&tab.display_name)).trim().to_owned();
            if !name.is_empty() {
                for stack in tab.display_items {
                    tabs.0.entry(stack.item()).or_default().push((stack, name.clone()));
                }
            }
        }
        tabs
    }
    fn names(&self, stack: &ItemStack) -> BTreeSet<String> {
        self.0.get(&stack.item()).into_iter().flatten().filter(|(shown, _)| shown.is_stackable_with(stack)).map(|(_, name)| name.clone()).collect()
    }
}

/// The orders of mods and of kinds of ingredient.
pub struct Orders {
    /// `ingredient-list-mod-sort-order.ini`.
    pub mods: Arc<Sorting>,
    /// `ingredient-list-type-sort-order.ini`.
    pub types: Arc<Sorting>,
}

/// The list, and the search in it.
pub struct Filter {
    elements: Vec<Element>,
    by_uid: HashMap<(IngredientType, Uid), usize>,
    indexes: [Index; Kind::ALL.len()],
    orders: Orders,
    /// The settings that the texts and the order were made with.
    made_with: (Search, Vec<IngredientSortStage>, u64, u64),
    text: String,
    matches: Option<Matches>,
    found: Option<Arc<[TypedIngredient]>>,
    dirty: HashSet<usize>,
    created: usize,
    changes: u64,
    contents: u64,
}

impl Filter {
    /// Everything JEI knows, sorted.
    pub fn new(cx: &Context, orders: Orders) -> Self {
        let config = crate::config::get();
        let mut filter = Self {
            elements: Vec::new(),
            by_uid: HashMap::new(),
            indexes: Default::default(),
            made_with: (config.search.clone(), config.ingredient_list.sort_stages.clone(), orders.mods.changes(), orders.types.changes()),
            orders,
            text: String::new(),
            matches: None,
            found: None,
            dirty: HashSet::new(),
            created: 0,
            changes: 0,
            contents: 0,
        };
        for ty in cx.jei.ingredients().types() {
            for ingredient in cx.jei.ingredients().all(&ty) {
                filter.push(cx, ingredient);
            }
        }
        log::info(format_args!("Added {} ingredients", filter.elements.len()));
        filter.make_texts(cx, &Kind::ALL, None);
        filter.sort(cx);
        for element in &mut filter.elements {
            element.first = element.sorted;
        }
        filter.update_hidden(cx);
        filter
    }
    fn key(cx: &Context, ingredient: &TypedIngredient) -> (IngredientType, Uid) {
        (ingredient.ty(), cx.jei.ingredients().uid(cx.host, ingredient, UidContext::Ingredient))
    }
    fn push(&mut self, cx: &Context, ingredient: TypedIngredient) -> Option<usize> {
        self.created += 1;
        let element = Element::new(cx, ingredient, self.created, &self.made_with.0)?;
        self.by_uid.insert(Self::key(cx, &element.ingredient), self.elements.len());
        self.elements.push(element);
        Some(self.elements.len() - 1)
    }
    /// Makes the texts of these kinds again, for these elements or for all.
    fn make_texts(&mut self, cx: &Context, kinds: &[Kind], only: Option<&[usize]>) {
        let search = self.made_with.0.clone();
        for &kind in kinds {
            let on = kind.mode(&search) != SearchMode::Disabled;
            let tabs = if on && kind == Kind::CreativeTab { Tabs::new(cx.host) } else { Tabs::default() };
            for (at, element) in self.elements.iter_mut().enumerate() {
                if only.is_none_or(|only| only.contains(&at)) {
                    element.texts[kind as usize] = if on { element.texts_of(cx, kind, &search, &tabs) } else { Vec::new() };
                }
            }
            self.indexes[kind as usize] = Index::new(self.elements.iter().enumerate().flat_map(|(at, element)| element.texts[kind as usize].iter().map(move |text| (text.clone(), at as u32))));
        }
        self.contents += 1;
        self.found = None;
    }

    /// `IngredientSorter`.
    fn sort(&mut self, cx: &Context) {
        const USUAL: [IngredientSortStage; 3] = [IngredientSortStage::IngredientType, IngredientSortStage::ModName, IngredientSortStage::CreativeMenu];
        let stages = if self.made_with.1.is_empty() { USUAL.to_vec() } else { self.made_with.1.clone() };
        let mut order: Vec<usize> = (0..self.elements.len()).collect();
        // The first stage counts most, so it sorts last. Every sort keeps the order of equals: that of the
        // very first sort, and not of the one before this.
        order.sort_by_key(|&at| self.elements[at].first);
        for stage in stages.iter().rev() {
            self.sort_by(cx, *stage, &mut order);
        }
        for (place, at) in order.into_iter().enumerate() {
            self.elements[at].sorted = place;
        }
        self.found = None;
    }
    fn sort_by(&self, cx: &Context, stage: IngredientSortStage, order: &mut [usize]) {
        fn by<K>(order: &mut [usize], elements: &[Element], key: impl Fn(&Element) -> K, compare: impl Fn(&K, &K) -> Ordering) {
            let keys: Vec<K> = elements.iter().map(key).collect();
            order.sort_by(|&a, &b| compare(&keys[a], &keys[b]));
        }
        let elements = &self.elements;
        match stage {
            IngredientSortStage::CreativeMenu => by(order, elements, |element| element.created, Ord::cmp),
            IngredientSortStage::Alphabetical => by(order, elements, |element| element.names[0].encode_utf16().collect::<Vec<_>>(), Ord::cmp),
            IngredientSortStage::ModName => {
                let names: BTreeSet<String> = elements.iter().map(|element| element.mods[0].1.clone()).collect();
                let names: Vec<_> = names.into_iter().collect();
                let sorting = self.orders.mods.snapshot(&Shared(cx.host), &names);
                by(order, elements, |element| element.mods[0].1.clone(), |a, b| sorting.compare(a, b));
            }
            IngredientSortStage::IngredientType => {
                let sorting = self.types(cx);
                by(order, elements, |element| element.ingredient.ty(), |a, b| sorting.compare(a.java_class(), b.java_class()));
            }
            IngredientSortStage::MaxDurability => by(order, elements, |element| element.ingredient.item().map_or(0, |stack| max_damage(cx.host, stack)), |a, b| b.cmp(a)),
            IngredientSortStage::Tag => {
                let mut counts = HashMap::new();
                // Those without a tag come last.
                let keys: Vec<String> = elements.iter().map(|element| biggest_tag(cx, &element.ingredient, &mut counts)).collect();
                order.sort_by(|&a, &b| (keys[a].is_empty(), &keys[a]).cmp(&(keys[b].is_empty(), &keys[b])));
            }
            IngredientSortStage::Armor => by(
                order,
                elements,
                |element| element.ingredient.item().map(|stack| armor(cx.host, stack)).unwrap_or((false, 0, 1.0, 0)),
                |a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)).then(b.2.total_cmp(&a.2)).then(b.3.cmp(&a.3)),
            ),
        }
    }
    fn types(&self, cx: &Context) -> Arc<crate::config::sorting::Snapshot> {
        let types: Vec<String> = cx.jei.ingredients().types().iter().map(|ty| ty.java_class().to_owned()).collect();
        self.orders.types.snapshot(&Shared(cx.host), &types)
    }

    /// Takes over what changed in the settings since the last time.
    pub fn update(&mut self, cx: &Context) {
        let config = crate::config::get();
        let now = (config.search.clone(), config.ingredient_list.sort_stages.clone(), self.orders.mods.changes(), self.orders.types.changes());
        let before = std::mem::replace(&mut self.made_with, now);
        let (old, new) = (&before.0, &self.made_with.0);
        let mut kinds: Vec<Kind> = Kind::ALL.into_iter().filter(|kind| kind.mode(old) != kind.mode(new)).collect();
        let mut also = |kind: Kind, changed: bool| {
            if changed && !kinds.contains(&kind) {
                kinds.push(kind);
            }
        };
        also(Kind::Tooltip, old.advanced_tooltips != new.advanced_tooltips);
        also(Kind::Mod, (old.mod_ids, old.mod_aliases, old.short_mod_names) != (new.mod_ids, new.mod_aliases, new.short_mod_names));
        also(Kind::Name, old.ingredient_aliases != new.ingredient_aliases);
        let sort = (&before.1, before.2, before.3) != (&self.made_with.1, self.made_with.2, self.made_with.3);
        let types = before.3 != self.made_with.3;
        if old.ingredient_aliases != new.ingredient_aliases {
            let search = new.clone();
            for element in &mut self.elements {
                element.find_aliases(cx, &search);
            }
        }
        let dirty: Vec<usize> = std::mem::take(&mut self.dirty).into_iter().collect();
        if !dirty.is_empty() {
            for &at in &dirty {
                let (created, sorted, first, visible) = (self.elements[at].created, self.elements[at].sorted, self.elements[at].first, self.elements[at].visible);
                if let Some(element) = Element::new(cx, self.elements[at].ingredient.clone(), created, &self.made_with.0) {
                    self.elements[at] = Element { sorted, first, visible, ..element };
                }
            }
            let rest: Vec<Kind> = Kind::ALL.into_iter().filter(|kind| !kinds.contains(kind)).collect();
            self.make_texts(cx, &rest, Some(&dirty));
        }
        if !kinds.is_empty() {
            self.make_texts(cx, &kinds, None);
        }
        if sort || !dirty.is_empty() {
            self.sort(cx);
        }
        if types {
            self.update_hidden(cx);
        }
        if sort || types || !dirty.is_empty() || !kinds.is_empty() {
            self.changes += 1;
        }
    }

    /// `updateHidden`: after hide mode was turned on or off, or a mod hid something.
    pub fn update_hidden(&mut self, cx: &Context) {
        let types = self.types(cx);
        let mut changed = false;
        for element in &mut self.elements {
            let visible = types.is_visible(element.ingredient.ty().java_class()) && cx.jei.ingredients().is_visible(cx, &element.ingredient, UidContext::Ingredient);
            changed |= std::mem::replace(&mut element.visible, visible) != visible;
        }
        if changed {
            self.found = None;
            self.changes += 1;
        }
    }
    /// A mod added, changed or hid something.
    pub fn change(&mut self, cx: &Context, change: &IngredientChange) {
        match change {
            IngredientChange::Added(ingredients) => {
                let new: Vec<usize> = ingredients.iter().filter(|ingredient| !self.by_uid.contains_key(&Self::key(cx, ingredient))).cloned().collect::<Vec<_>>().into_iter().filter_map(|ingredient| self.push(cx, ingredient)).collect();
                if !new.is_empty() {
                    self.make_texts(cx, &Kind::ALL, Some(&new));
                }
                self.changes += 1;
                self.found = None;
                self.update_hidden(cx);
            }
            IngredientChange::Updated(ingredients) => {
                for ingredient in ingredients {
                    if let Some(&at) = self.by_uid.get(&Self::key(cx, ingredient)) {
                        self.elements[at].ingredient = ingredient.clone();
                        self.dirty.insert(at);
                        self.changes += 1;
                    }
                }
            }
            // What is gone stays, hidden.
            IngredientChange::Removed(_) => {}
            IngredientChange::Visibility(..) => self.update_hidden(cx),
        }
    }

    /// Searches another way.
    pub fn set_matches(&mut self, matches: Option<Matches>) {
        self.matches = matches;
    }
    /// What is searched for.
    pub fn text(&self) -> &str {
        &self.text
    }
    /// Searches for something else. True when it is something else.
    pub fn set_text(&mut self, text: &str) -> bool {
        if self.text == text {
            return false;
        }
        text.clone_into(&mut self.text);
        self.found = None;
        self.changes += 1;
        true
    }
    /// How often what is found may have changed.
    pub fn changes(&self) -> u64 {
        self.changes
    }
    /// How often the texts changed.
    pub fn contents(&self) -> u64 {
        self.contents
    }
    /// `getElements`: what is found, in its order.
    pub fn found(&mut self, cx: &Context) -> Arc<[TypedIngredient]> {
        self.update(cx);
        if let Some(found) = &self.found {
            return found.clone();
        }
        let marked = self.search(&lower(cx.host, &self.text));
        let mut found: Vec<&Element> = self.elements.iter().zip(marked).filter(|(element, found)| *found && element.visible).map(|(element, _)| element).collect();
        found.sort_by_key(|element| element.sorted);
        let found: Arc<[TypedIngredient]> = found.into_iter().map(|element| element.ingredient.clone()).collect();
        self.found = Some(found.clone());
        found
    }
    fn search(&self, text: &str) -> Vec<bool> {
        let search = &self.made_with.0;
        let tokens = tokenize(text);
        let mut any = false;
        let mut all = vec![false; self.elements.len()];
        for group in split(&tokens) {
            let of = |exclusion: bool| group.iter().filter(move |token| token.exclusion == exclusion).filter_map(|token| Kind::parse(&token.text, search)).collect::<Vec<_>>();
            let (wanted, unwanted) = (of(false), of(true));
            if wanted.is_empty() && unwanted.is_empty() {
                continue;
            }
            any = true;
            let mut found = vec![!wanted.is_empty(); self.elements.len()];
            for word in wanted {
                let these = self.find(word);
                found.iter_mut().zip(these).for_each(|(found, this)| *found &= this);
            }
            if !unwanted.is_empty() && !found.contains(&true) {
                // As in JEI: when nothing is found, what isn't wanted is taken from everything.
                found.fill(true);
            }
            for word in unwanted {
                let these = self.find(word);
                found.iter_mut().zip(these).for_each(|(found, this)| *found &= !this);
            }
            all.iter_mut().zip(found).for_each(|(all, found)| *all |= found);
        }
        if any { all } else { vec![true; self.elements.len()] }
    }
    fn find(&self, (kind, word): (Kind, &str)) -> Vec<bool> {
        let mut found = vec![false; self.elements.len()];
        if kind == Kind::Name {
            for kind in Kind::ALL.into_iter().filter(|kind| kind.mode(&self.made_with.0) == SearchMode::Enabled) {
                self.indexes[kind as usize].find(word, self.matches.as_ref(), &mut found);
            }
        } else {
            self.indexes[kind as usize].find(word, self.matches.as_ref(), &mut found);
        }
        found
    }
    /// Every text of a kind once, sorted, to suggest while typing.
    pub fn suggestions(&mut self, cx: &Context, kind: Kind) -> Vec<String> {
        self.update(cx);
        let all: BTreeSet<&String> = self.elements.iter().flat_map(|element| &element.texts[kind as usize]).collect();
        all.into_iter().cloned().collect()
    }
}

/// The default order of mods: Minecraft, and then by name.
pub fn mod_order(a: &str, b: &str) -> Ordering {
    (a != "Minecraft").cmp(&(b != "Minecraft")).then_with(|| a.encode_utf16().cmp(b.encode_utf16()))
}
/// The default order of kinds: items, and then by name.
pub fn type_order(a: &str, b: &str) -> Ordering {
    let item = IngredientType::item();
    (a != item.java_class()).cmp(&(b != item.java_class())).then_with(|| a.encode_utf16().cmp(b.encode_utf16()))
}

/// `getTagForSorting`: the tag of it with the most items in it.
fn biggest_tag(cx: &Context, ingredient: &TypedIngredient, counts: &mut HashMap<Identifier, usize>) -> String {
    let Some(helper) = cx.jei.ingredients().helper(&ingredient.ty()) else { return String::new() };
    let mut best: Option<(usize, Identifier)> = None;
    for tag in helper.tags(cx.host, ingredient) {
        let count = *counts.entry(tag.clone()).or_insert_with(|| {
            if tag.to_string() == "itemfilters:check_nbt" {
                return 0;
            }
            host_tag_size(cx.host, &tag)
        });
        // The first of equals.
        if best.as_ref().is_none_or(|(most, _)| count > *most) {
            best = Some((count, tag));
        }
    }
    best.map(|(_, tag)| tag.path().to_owned()).unwrap_or_default()
}
fn host_tag_size(host: &dyn ClientHost, tag: &Identifier) -> usize {
    host.tags().key(tag).and_then(|key| host.tags().items(key)).map_or(0, |items| items.len())
}

/// `EquipmentSlot.getIndex`, and the place itself.
fn worn_at(slot: &str) -> (i32, EquipmentSlot) {
    match slot {
        "head" => (3, EquipmentSlot::Head),
        "chest" => (2, EquipmentSlot::Chest),
        "legs" => (1, EquipmentSlot::Legs),
        "offhand" => (1, EquipmentSlot::OffHand),
        "feet" => (0, EquipmentSlot::Feet),
        // What animals wear stands behind the boots, not between them.
        "body" => (-1, EquipmentSlot::Body),
        "saddle" => (-1, EquipmentSlot::Saddle),
        "mainhand" => (0, EquipmentSlot::MainHand),
        _ => (0, EquipmentSlot::Chest),
    }
}
/// `getArmorComparator`: whether it is worn, where, how much it protects, and how long it lasts.
///
/// JEI asks how much everything protects on the chest, so helmets, leggings and boots all come out as nothing. Ours asks for the
/// place where it is worn, the pack owner chose that (map, D106).
fn armor(host: &dyn ClientHost, stack: &ItemStack) -> (bool, i32, f64, i32) {
    let worn = crate::ingredients::component(host, stack, "minecraft:equippable").is_some();
    let name = match host.item_default_component(stack.item(), "minecraft:equippable") {
        Some(Tag::Compound(equippable)) => match equippable.get(&"slot".into()) {
            Some(Tag::String(slot)) => slot.to_string_lossy(),
            _ => String::new(),
        },
        _ => String::new(),
    };
    let (slot, place) = worn_at(&name);
    let mut protects = 1.0;
    for entry in host.item_default_attribute_modifiers(stack.item(), place).unwrap_or_default() {
        if entry.attribute.to_string() == "minecraft:armor" {
            protects += match entry.modifier.operation {
                AttributeOperation::AddMultipliedTotal => protects * entry.modifier.amount,
                // The base is 1.
                _ => entry.modifier.amount,
            };
        }
    }
    (worn, slot, protects, if worn { max_damage(host, stack) } else { 0 })
}

#[cfg(test)]
impl Orders {
    /// Orders without files.
    pub fn test() -> Self {
        Self { mods: Arc::new(Sorting::in_memory(mod_order, false)), types: Arc::new(Sorting::in_memory(type_order, true)) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    fn list(all: &[&'static str], jei: &Jei) -> Filter {
        let cx = Context { host: &Player, jei };
        jei.ingredients().add_extra(&Player, all.iter().map(|&text| word(text)).collect());
        Filter::new(&cx, Orders::test())
    }

    #[test]
    fn equals_keep_the_order_of_the_first_sort() {
        let _turn = settings(|config| config.ingredient_list.sort_stages = vec![IngredientSortStage::CreativeMenu]);
        let jei = jei();
        let cx = Context { host: &Player, jei: &jei };
        let mut filter = list(&["iron", "gold", "coal"], &jei);
        let mut sorted_by = |stage| {
            crate::config::change(|config| config.ingredient_list.sort_stages = vec![stage]);
            filter.update(&cx);
            filter.found(&cx).iter().map(read).collect::<Vec<_>>()
        };
        assert_eq!(sorted_by(IngredientSortStage::Alphabetical), ["coal", "gold", "iron"]);
        // All three last equally long, so this one changes nothing.
        assert_eq!(sorted_by(IngredientSortStage::MaxDurability), ["iron", "gold", "coal"]);
    }

    #[test]
    fn a_search_finds_what_jei_finds() {
        let _turn = settings(|config| {
            config.ingredient_list.sort_stages = vec![IngredientSortStage::Alphabetical];
            config.search.identifier = SearchMode::RequirePrefix;
        });
        let jei = jei();
        let cx = Context { host: &Player, jei: &jei };
        let mut filter = list(&["gold ore", "gold", "iron ore", "hidden", "iron"], &jei);
        let mut find = |text: &str| {
            filter.set_text(text);
            filter.found(&cx).iter().map(read).collect::<Vec<_>>()
        };
        assert_eq!(find(""), ["gold", "gold ore", "iron", "iron ore"]);
        assert_eq!(find("GOLD"), ["gold", "gold ore"]);
        assert_eq!(find("iron ore"), ["iron ore"]);
        assert_eq!(find("\"n o\" | gold -ore"), ["gold", "iron ore"]);
        assert_eq!(find("-ore"), ["gold", "iron"]);
        assert_eq!(find("@"), ["gold", "gold ore", "iron", "iron ore"]);
        assert_eq!(find("@test"), ["gold", "gold ore", "iron", "iron ore"]);
        assert_eq!(find("test"), Vec::<&str>::new());
        assert_eq!(find("&test:gold_"), ["gold ore"]);
        // JEI does this too: nothing is called nothing, and then everything but gold shows.
        assert_eq!(find("nothing -gold"), ["iron", "iron ore"]);
    }
    #[test]
    fn letters_of_a_mods_name() {
        assert_eq!(short_names("Just Enough Items"), ["JEI", "JuEnIt"]);
        assert_eq!(short_names("FramedBlocks"), ["FB", "FrBl"]);
        assert_eq!(short_names("minecraft"), Vec::<String>::new());
    }
    #[test]
    fn colour_codes_are_not_searched() {
        assert_eq!(strip("§aGreen §Lwords§ §z§"), "Green words§ §z§");
    }
}
