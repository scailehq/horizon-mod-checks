//! Orders that the player can change, such as that of the recipe pages: MezzConfig's `SortingConfig`.
//! The file has every known value, those that are shown and those that are hidden.
use super::file::{Folder, Look, back_up, look};
use super::value::Raw;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// How two values are ordered when the player has not said so.
pub type Order = fn(&str, &str) -> Ordering;

/// The values as they are saved.
#[derive(Clone, Debug, Default, PartialEq)]
struct Saved {
    shown: Vec<String>,
    hidden: Vec<String>,
}

/// The order at one moment (`ISortingSnapshot`).
#[derive(Debug)]
pub struct Snapshot {
    index: HashMap<String, usize>,
    default: Order,
}

impl Snapshot {
    /// The shown ones in their order.
    #[cfg(test)]
    fn sorted(&self) -> Vec<String> {
        let mut all: Vec<_> = self.index.iter().collect();
        all.sort_by_key(|(_, at)| **at);
        all.into_iter().map(|(value, _)| value.clone()).collect()
    }
    /// Which comes first. Hidden and unknown ones come last.
    pub fn compare(&self, a: &str, b: &str) -> Ordering {
        let at = |value: &str| self.index.get(value).copied().unwrap_or(usize::MAX);
        at(a).cmp(&at(b)).then_with(|| (self.default)(a, b))
    }
    /// Whether it is shown.
    pub fn is_visible(&self, value: &str) -> bool {
        self.index.contains_key(value)
    }
}

#[derive(Default)]
struct State {
    saved: Option<Saved>,
    snapshot: Option<(Vec<String>, Arc<Snapshot>)>,
    /// What is saved isn't in the file yet.
    needs_write: bool,
    /// The file is there and can't be read, so it isn't written over.
    unreadable: bool,
    /// The older file couldn't be taken over, so only the player's own change is written.
    waits_for_player: bool,
    /// The file that was wrong, and gets corrected.
    correct: Option<String>,
    looked_for_older: bool,
    changes: u64,
}

/// One order and its file.
pub struct Sorting {
    /// The file's name, or none when it is only kept while the game runs.
    name: Option<&'static str>,
    default: Order,
    can_hide: bool,
    player: Option<String>,
    state: Mutex<State>,
}

impl Sorting {
    /// `player` is the id that older files are under.
    pub fn new(name: &'static str, default: Order, can_hide: bool, player: Option<String>) -> Self {
        Self { name: Some(name), default, can_hide, player, state: Mutex::default() }
    }
    /// Without a file.
    #[cfg(test)]
    pub fn in_memory(default: Order, can_hide: bool) -> Self {
        Self { name: None, default, can_hide, player: None, state: Mutex::default() }
    }
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn own(&self) -> Option<String> {
        self.name.map(|name| format!("jei/client/{name}"))
    }
    fn by_default(&self, mut values: Vec<String>) -> Vec<String> {
        values.sort_by(|a, b| (self.default)(a, b));
        values
    }

    /// How often the player changed it. When this is another number, snapshots are old.
    pub fn changes(&self) -> u64 {
        self.state().changes
    }

    /// `getSnapshot`: the order of these values. New ones come last, and are saved.
    pub fn snapshot(&self, folder: &dyn Folder, all: &[String]) -> Arc<Snapshot> {
        let mut state = self.state();
        if !state.needs_write
            && let Some((values, snapshot)) = &state.snapshot
            && values == all
        {
            return snapshot.clone();
        }
        let values = distinct(all);
        let before = self.saved(folder, &mut state);
        let known: HashSet<&String> = before.shown.iter().chain(&before.hidden).collect();
        let new = self.by_default(values.iter().filter(|value| !known.contains(value)).cloned().collect());
        let mut saved = before.clone();
        saved.shown.extend(new);
        if state.needs_write || saved != before {
            state.saved = Some(saved.clone());
            state.needs_write = state.waits_for_player || !self.save(folder, &mut state, &saved);
        }
        let now: HashSet<&String> = values.iter().collect();
        let sorted: Vec<String> = saved.shown.into_iter().filter(|value| now.contains(value)).collect();
        let index = sorted.into_iter().enumerate().map(|(at, value)| (value, at)).collect();
        let snapshot = Arc::new(Snapshot { index, default: self.default });
        state.snapshot = Some((all.to_vec(), snapshot.clone()));
        snapshot
    }

    /// `setSortedValues`, which only a screen for settings would use: the player's own order. Those of `all` that aren't in `sorted` are hidden.
    /// True when this changed something.
    #[cfg(test)]
    pub fn set(&self, folder: &dyn Folder, all: &[String], sorted: &[String]) -> bool {
        let mut state = self.state();
        let all = distinct(all);
        let sorted: Vec<String> = distinct(sorted).into_iter().filter(|value| all.contains(value)).collect();
        let before = self.saved(folder, &mut state);
        let saved = self.with(&before, &all, sorted);
        let changed = saved != before;
        if state.needs_write || changed {
            state.saved = Some(saved.clone());
            state.waits_for_player = false;
            state.needs_write = !self.save(folder, &mut state, &saved);
        }
        if changed {
            state.snapshot = None;
            state.changes += 1;
        }
        changed
    }

    /// `updateSavedValues`. What isn't there now, such as that of a mod taken out for a while, stays.
    fn with(&self, before: &Saved, all: &[String], sorted: Vec<String>) -> Saved {
        let chosen: HashSet<String> = sorted.iter().cloned().collect();
        let now: HashSet<&String> = all.iter().collect();
        let mut shown = sorted;
        shown.extend(before.shown.iter().filter(|value| !chosen.contains(*value) && !now.contains(value)).cloned());
        if !self.can_hide {
            let mut seen: HashSet<String> = shown.iter().cloned().collect();
            let rest = all.iter().chain(&before.hidden).filter(|value| seen.insert((*value).clone())).cloned().collect();
            shown.extend(self.by_default(rest));
            return Saved { shown, hidden: Vec::new() };
        }
        let mut hidden: Vec<String> = before.hidden.iter().filter(|value| !chosen.contains(*value)).cloned().collect();
        hidden.extend(self.by_default(all.iter().filter(|value| !chosen.contains(*value)).cloned().collect()));
        Saved { shown, hidden: distinct(&hidden) }
    }

    fn saved(&self, folder: &dyn Folder, state: &mut State) -> Saved {
        self.take_over(folder, state);
        if let Some(saved) = &state.saved {
            return saved.clone();
        }
        let saved = self.load(folder, state);
        state.saved = Some(saved.clone());
        saved
    }

    fn load(&self, folder: &dyn Folder, state: &mut State) -> Saved {
        let Some(name) = self.own() else { return Saved::default() };
        let (read, wrong) = match look(folder, &name) {
            Look::Missing => return Saved::default(),
            Look::Unreadable(why) => {
                crate::log::error(format_args!("Failed to load sort order config from file: {name}: {why}"));
                state.unreadable = true;
                return Saved::default();
            }
            Look::NoText => (Saved::default(), vec!["it isn't text".to_owned()]),
            Look::Text(text) => read(&text),
        };
        if !wrong.is_empty() {
            crate::log::error(format_args!("Malformed sort order config file '{name}' will be backed up and corrected: {}", wrong.join("; ")));
        }
        let saved = self.normal(&read);
        if !wrong.is_empty() || saved != read {
            state.needs_write = true;
            state.correct = Some(name);
        }
        saved
    }

    /// `normalizeSavedValues`.
    fn normal(&self, saved: &Saved) -> Saved {
        let mut shown = distinct(&saved.shown);
        let mut hidden: Vec<String> = distinct(&saved.hidden).into_iter().filter(|value| !shown.contains(value)).collect();
        if !self.can_hide {
            shown.extend(self.by_default(std::mem::take(&mut hidden)));
        }
        Saved { shown, hidden }
    }

    fn save(&self, folder: &dyn Folder, state: &mut State, saved: &Saved) -> bool {
        let Some(own) = self.own() else { return true };
        if state.unreadable {
            return false;
        }
        let name = state.correct.clone().unwrap_or(own);
        if state.correct.is_some() {
            back_up(folder, &name);
        }
        let done = folder.write(&name, &write(saved));
        if done {
            state.correct = None;
        }
        done
    }

    /// `LegacySortingConfigMigrator`: an older JEI's file is only the values, one on each line.
    fn take_over(&self, folder: &dyn Folder, state: &mut State) {
        let (Some(name), Some(own)) = (self.name, self.own()) else { return };
        if std::mem::replace(&mut state.looked_for_older, true) || !matches!(look(folder, &own), Look::Missing) {
            return;
        }
        let older = self.player.iter().map(|id| format!("jei/players/{id}/{name}")).chain([format!("jei/{name}")]);
        for older in older {
            let text = match look(folder, &older) {
                Look::Missing => continue,
                Look::Text(text) => text,
                Look::NoText | Look::Unreadable(_) => {
                    crate::log::error(format_args!("Failed to migrate legacy sorting config file '{older}' to '{own}'; the source was preserved."));
                    state.waits_for_player = true;
                    return;
                }
            };
            back_up(folder, &older);
            let values = distinct(&text.lines().filter(|line| !line.trim().is_empty()).map(str::to_owned).collect::<Vec<_>>());
            // As in Java, on top of the pack's own order.
            let before = self.load(folder, state);
            let saved = self.with(&before, &values, values.clone());
            if folder.write(&own, &write(&saved)) {
                crate::log::info(format_args!("Migrated legacy sorting config file '{older}' to '{own}'; the source was preserved."));
                (state.needs_write, state.correct) = (false, None);
                state.saved = Some(saved);
            } else {
                state.waits_for_player = true;
            }
            return;
        }
    }
}

fn distinct(values: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    values.iter().filter(|value| seen.insert(*value)).cloned().collect()
}

fn write(saved: &Saved) -> String {
    let line = |value: &String| format!("\\={}\n", Raw::Text(value.clone()).write());
    let lines = |values: &[String]| values.iter().map(line).collect::<String>();
    format!("[visible]\n{}[hidden]\n{}", lines(&saved.shown), lines(&saved.hidden))
}

/// `parseSavedValues`: what can be read, and what was wrong.
fn read(text: &str) -> (Saved, Vec<String>) {
    let mut saved = Saved::default();
    let mut wrong = Vec::new();
    let (mut shown, mut hidden) = (0, 0);
    let mut section: Option<bool> = None;
    for (number, line) in text.lines().enumerate() {
        let number = number + 1;
        let count = match line {
            "[visible]" => {
                section = Some(true);
                &mut shown
            }
            "[hidden]" => {
                section = Some(false);
                &mut hidden
            }
            line if line.trim().is_empty() => continue,
            line => {
                match (section, line.strip_prefix("\\=")) {
                    (None, _) => wrong.push(format!("Line {number} appears before a valid section.")),
                    (_, None) => wrong.push(format!("Line {number} must use an encoded serializer value beginning with \\=.")),
                    (Some(is_shown), Some(encoded)) => match Raw::read(encoded) {
                        Ok(Raw::Text(value)) => {
                            if Raw::Text(value.clone()).write() != encoded {
                                wrong.push(format!("Line {number} uses a non-canonical value encoding."));
                            }
                            if is_shown { saved.shown.push(value) } else { saved.hidden.push(value) }
                        }
                        Ok(Raw::List(_)) => wrong.push(format!("Line {number} has an invalid serialized value: Expected a scalar config value.")),
                        Err(why) => wrong.push(format!("Line {number} has an invalid serialized value: {why}")),
                    },
                }
                continue;
            }
        };
        *count += 1;
        if *count > 1 {
            wrong.push(format!("Line {number} repeats section {line}."));
        }
    }
    for (count, name) in [(shown, "[visible]"), (hidden, "[hidden]")] {
        if count == 0 {
            wrong.push(format!("Missing required section: {name}"));
        }
    }
    (saved, wrong)
}

/// The order of recipe pages: crafting, the rest of Minecraft's, and then by name.
pub fn recipe_pages(a: &str, b: &str) -> Ordering {
    let first = |value: &str| (value != "minecraft:crafting", !value.starts_with("minecraft"));
    first(a).cmp(&first(b)).then_with(|| a.encode_utf16().cmp(b.encode_utf16()))
}

#[cfg(test)]
mod tests {
    //! The cases of MezzConfig's own `SortingConfigTest`.
    use super::*;
    use crate::config::file::pretend::Files;

    const OWN: &str = "jei/client/order.ini";

    fn order(can_hide: bool) -> Sorting {
        Sorting::new("order.ini", |a, b| a.cmp(b), can_hide, Some("player".into()))
    }
    fn all(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }
    fn file(shown: &[&str], hidden: &[&str]) -> String {
        let lines = |values: &[&str]| values.iter().map(|value| format!("\\={value}\n")).collect::<String>();
        format!("[visible]\n{}[hidden]\n{}", lines(shown), lines(hidden))
    }

    #[test]
    fn new_values_come_last_in_their_own_order() {
        let files = Files::with(&[(OWN, &file(&["second", "first"], &[]))]);
        assert_eq!(order(false).snapshot(&files, &all(&["third", "first", "second"])).sorted(), all(&["second", "first", "third"]));
        assert_eq!(files.text(OWN), file(&["second", "first", "third"], &[]));
    }

    #[test]
    fn hidden_values_stay_hidden_and_new_ones_show() {
        let files = Files::default();
        let sorting = order(true);
        assert_eq!(sorting.snapshot(&files, &all(&["a", "b"])).sorted(), all(&["a", "b"]));
        assert!(sorting.set(&files, &all(&["a", "b"]), &all(&["a"])));
        assert!(!sorting.set(&files, &all(&["a", "b"]), &all(&["a"])));
        assert_eq!(sorting.changes(), 1);
        assert_eq!(sorting.snapshot(&files, &all(&["a", "b", "c"])).sorted(), all(&["a", "c"]));
        assert_eq!(order(true).snapshot(&files, &all(&["a", "b", "c", "d"])).sorted(), all(&["a", "c", "d"]));
        // A mod that is out for a while keeps its place.
        assert!(sorting.set(&files, &all(&["c", "d"]), &all(&["d", "c"])));
        assert_eq!(files.text(OWN), file(&["d", "c", "a"], &["b"]));
    }

    #[test]
    fn a_snapshot_keeps_its_order_after_a_change() {
        let files = Files::default();
        let sorting = order(true);
        let values = all(&["first", "second", "third"]);
        sorting.set(&files, &values, &all(&["second", "first"]));
        let before = sorting.snapshot(&files, &values);
        sorting.set(&files, &values, &all(&["third"]));
        assert_eq!(before.sorted(), all(&["second", "first"]));
        let mut sorted = all(&["added", "first", "second", "third"]);
        sorted.sort_by(|a, b| before.compare(a, b));
        assert_eq!(sorted, all(&["second", "first", "added", "third"]));
        assert!(!sorting.snapshot(&files, &values).is_visible("first"));
    }

    #[test]
    fn the_file_is_there_after_the_first_look() {
        let files = Files::default();
        assert_eq!(order(false).snapshot(&files, &all(&["second", "first"])).sorted(), all(&["first", "second"]));
        assert_eq!(files.text(OWN), file(&["first", "second"], &[]));
    }

    #[test]
    fn a_wrong_file_is_kept_beside_and_corrected() {
        let files = Files::with(&[(OWN, "before\n[visible]\n\\=first\nsecond\n")]);
        assert_eq!(order(false).snapshot(&files, &all(&["first", "second"])).sorted(), all(&["first", "second"]));
        assert_eq!(files.text(OWN), file(&["first", "second"], &[]));
        assert_eq!(files.text(&format!("{OWN}.bak.1")), "before\n[visible]\n\\=first\nsecond\n");
        // Twice the same, and hidden in an order that hides nothing.
        let files = Files::with(&[(OWN, &file(&["b", "b"], &["c", "b"]))]);
        assert_eq!(order(false).snapshot(&files, &all(&["a", "b", "c"])).sorted(), all(&["b", "c", "a"]));
    }

    #[test]
    fn odd_values_come_back_the_same() {
        let files = Files::default();
        let values = all(&["", "[hidden]", "\\value", "a = b", "new"]);
        order(true).set(&files, &values, &all(&["", "\\value", "a = b"]));
        assert_eq!(order(true).snapshot(&files, &values).sorted(), all(&["", "\\value", "a = b"]));
        assert_eq!(files.count_backups(), 0);
    }

    #[test]
    fn an_older_file_is_taken_over_once() {
        let old = "jei/players/player/order.ini";
        let files = Files::with(&[(old, "third\n\nfirst\nthird\n"), ("jei/order.ini", "not this one")]);
        assert_eq!(order(true).snapshot(&files, &all(&["first", "second", "third"])).sorted(), all(&["third", "first", "second"]));
        assert!(files.has(old) && files.has(&format!("{old}.bak.1")));
        assert_eq!(files.text(OWN), file(&["third", "first", "second"], &[]));
    }

    #[test]
    fn crafting_is_the_first_page() {
        let mut pages = ["create:mixing", "minecraft:smelting", "ae2:inscriber", "minecraft:crafting", "minecraft:anvil"];
        pages.sort_by(|a, b| recipe_pages(a, b));
        assert_eq!(pages, ["minecraft:crafting", "minecraft:anvil", "minecraft:smelting", "ae2:inscriber", "create:mixing"]);
    }
}
