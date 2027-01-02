//! What the player keeps for each world, in files: bookmarks, what they looked up, and what they
//! hid. `BookmarkList`, `LookupHistory`, `EditModeConfig` and their JSON.
use super::element::{Bookmark, Element, Kept};
use crate::api::*;
use crate::config::{self, BookmarkAddPosition, file::Folder};
use mod_api::Identifier;
use mod_api::ClientServer;
use mod_api::serde_json::{Map, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

const DELAY: Duration = Duration::from_secs(5);

/// `PathUtil.sanitizePathName`, with Minecraft's `FileUtil.sanitizeName`: a name that every computer
/// can use for a folder.
fn folder_name(name: &str) -> String {
    let cleaned: String = name.chars().map(|c| if "\n\r\t\0\u{c}`?*\\<>|\":/.".contains(c) { '_' } else { c }).collect();
    let cleaned = cleaned.trim_matches(|c| c <= ' ');
    let upper = cleaned.to_uppercase();
    let numbered = ["COM", "LPT"].iter().any(|port| upper.strip_prefix(port).is_some_and(|rest| matches!(rest.as_bytes(), [b'1'..=b'9'])));
    match cleaned {
        "" => "_".into(),
        _ if numbered || ["COM", "CON", "PRN", "AUX", "NUL", "CLOCK$"].contains(&&*upper) => format!("_{cleaned}_"),
        _ => cleaned.into(),
    }
}

/// `getAddressName`: the address without the usual port.
fn address_name(address: &str) -> Option<String> {
    let (host, port) = match address.strip_prefix('[') {
        Some(rest) => {
            let (host, port) = rest.split_once(']')?;
            (host, if port.is_empty() { None } else { Some(port.strip_prefix(':')?) })
        }
        None => match address.split_once(':') {
            Some((host, port)) if !port.contains(':') => (host, Some(port)),
            Some(_) => (address, None),
            None => (address, None),
        },
    };
    if host.is_empty() {
        return None;
    }
    let host = folder_name(&host.to_lowercase());
    match port.map(str::parse::<u16>) {
        None | Some(Ok(25565)) => Some(host),
        Some(Ok(port)) => Some(format!("{host} {port}")),
        Some(Err(_)) => None,
    }
}

/// `ServerConfigPathUtil.getWorldPath`: the folder for the world that is open. Horizon doesn't tell
/// a mod what the player calls a server, so there the name is the address.
pub fn world_folder(server: &ClientServer) -> Option<String> {
    if server.integrated_local {
        return Some(format!("jei/world/local/{}", folder_name(server.save_folder.as_deref()?)));
    }
    let address = server.address.as_deref()?;
    Some(format!("jei/world/server/{}", folder_name(&address_name(address).unwrap_or_else(|| address.into()))))
}

/// `JsonArrayFileHelper.write`: one line for each, after one with the version.
fn write_array(version: i64, all: impl IntoIterator<Item = Value>) -> String {
    let first = Value::Object(Map::from_iter([("version".to_owned(), version.into())]));
    let lines: Vec<String> = std::iter::once(first).chain(all).map(|line| format!("  {line}")).collect();
    format!("[\n{}\n]", lines.join(",\n"))
}

/// `JsonArrayFileHelper.read`. None of it when it is from another version.
fn read_array(version: i64, text: &str) -> Result<Vec<Value>, String> {
    let Value::Array(mut all) = mod_api::serde_json::from_str(text).map_err(|error| error.to_string())? else {
        return Err("Expected an array".into());
    };
    if all.first().and_then(|first| first.get("version")).and_then(Value::as_i64) != Some(version) {
        return Ok(Vec::new());
    }
    all.remove(0);
    Ok(all)
}

impl Bookmark {
    /// `BookmarkFactory.create`: an ingredient, with its usual amount.
    pub fn of(cx: &Context, ingredient: &TypedIngredient) -> Self {
        let ingredient = cx.jei.ingredients().normalize(ingredient);
        let name = cx.jei.ingredients().to_json(cx.host, &ingredient).map_or(Value::Null, Value::Object).to_string();
        Self::new(ingredient, Kept::Ingredient(name))
    }
    fn of_recipe(cx: &Context, page: &Identifier, recipe: &AnyRecipe, id: Identifier, shown: &TypedIngredient, shows_output: bool) -> Self {
        Self::new(cx.jei.ingredients().normalize(shown), Kept::Recipe { page: page.clone(), recipe: recipe.clone(), id, shows_output })
    }
    /// `RecipeBookmark.create`: a recipe that is on the screen. None when it has no name, or nothing
    /// to show for it.
    pub fn of_layout(cx: &Context, layout: &RecipeLayout) -> Option<Self> {
        let id = layout.category().identifier(layout.recipe())?;
        let first = |role| layout.slots_of(role).find_map(|slot| slot.displayed(cx).or_else(|| slot.all(cx).into_iter().next()));
        let (shown, output) = first(Role::Output).map(|shown| (shown, true)).or_else(|| first(Role::Input).map(|shown| (shown, false)))?;
        Some(Self::of_recipe(cx, &layout.category().uid(), layout.recipe(), id, &shown, output))
    }
    fn to_json(&self, cx: &Context) -> Option<Value> {
        let mut json = Map::new();
        match &self.kept {
            Kept::Ingredient(_) => {
                json.insert("bookmarkType".into(), "INGREDIENT".into());
                json.extend(cx.jei.ingredients().to_json(cx.host, &self.ingredient)?);
            }
            Kept::Recipe { page, recipe, .. } => {
                json.insert("bookmarkType".into(), "RECIPE".into());
                json.insert("recipeType".into(), page.to_string().into());
                json.insert("recipe".into(), cx.jei.recipes().to_json(cx, page, recipe)?);
            }
        }
        Some(Value::Object(json))
    }
    fn from_json(cx: &Context, json: &Value) -> Option<Self> {
        match json.get("bookmarkType")?.as_str()? {
            "INGREDIENT" => Some(Self::of(cx, &cx.jei.ingredients().from_json(cx.host, json)?)),
            "RECIPE" => {
                let page = Identifier::parse(json.get("recipeType")?.as_str()?).ok()?;
                let category = cx.jei.recipes().category(&page)?;
                let recipe = cx.jei.recipes().from_json(cx, &page, json.get("recipe")?)?;
                let id = category.identifier(&recipe)?;
                let has = cx.jei.recipes().ingredients(cx, &page, &recipe, &[Role::Output, Role::Input]);
                let (shown, output) = has.of(Role::Output).next().map(|shown| (shown, true)).or_else(|| has.of(Role::Input).next().map(|shown| (shown, false)))?;
                Some(Self::of_recipe(cx, &page, &recipe, id, shown, output))
            }
            _ => None,
        }
    }
    /// `isRecipe`.
    pub fn is_recipe(&self, cx: &Context, page: &Identifier, recipe: &AnyRecipe) -> bool {
        self.recipe().is_some_and(|(own, _, id)| own == page && cx.jei.recipes().category(page).and_then(|category| category.identifier(recipe)).as_ref() == Some(id))
    }
}

/// A file that is written some seconds after its last change.
struct File {
    name: Option<String>,
    version: i64,
    kind: &'static str,
    changed: Option<Instant>,
}

impl File {
    fn read(&self, cx: &Context, folder: &dyn Folder) -> Vec<Arc<Bookmark>> {
        let Some(text) = self.name.as_ref().and_then(|name| folder.read(name)) else { return Vec::new() };
        let lines = read_array(self.version, &text).unwrap_or_else(|error| {
            crate::log::error(format_args!("Failed to load {}: {error}", self.kind));
            Vec::new()
        });
        let read = |line: Value| {
            let found = crate::log::guard(|| format!("Encountered an exception while loading {} from json: {line}", self.kind), || Bookmark::from_json(cx, &line)).flatten();
            if found.is_none() {
                crate::log::error(format_args!("Encountered an error when loading {} from json: {line}", self.kind));
            }
            found.map(Arc::new)
        };
        lines.into_iter().filter_map(read).collect()
    }
    fn write(&mut self, cx: &Context, folder: &dyn Folder, now: Option<Instant>, all: &[Arc<Bookmark>]) {
        if !self.changed.is_some_and(|changed| now.is_none_or(|now| now.duration_since(changed) >= DELAY)) {
            return;
        }
        self.changed = None;
        let Some(name) = &self.name else { return };
        let lines = all.iter().filter_map(|bookmark| {
            let json = bookmark.to_json(cx);
            if json.is_none() {
                crate::log::error(format_args!("Encountered an error when saving {}: {}", self.kind, bookmark.kept));
            }
            json
        });
        folder.write(name, &write_array(self.version, lines));
    }
}

fn elements(all: &[Arc<Bookmark>]) -> Arc<[Element]> {
    all.iter().map(|bookmark| Element::bookmarked(bookmark.clone())).collect()
}

/// `BookmarkList`.
pub struct Bookmarks {
    all: Vec<Arc<Bookmark>>,
    changes: u64,
    file: File,
}

impl Bookmarks {
    /// Those of a world: `loadBookmarks`.
    pub fn load(cx: &Context, folder: &dyn Folder, world: Option<&str>) -> Self {
        let file = File { name: world.map(|world| format!("{world}/bookmarks.json")), version: 3, kind: "bookmark", changed: None };
        let mut all: Vec<Arc<Bookmark>> = Vec::new();
        for bookmark in file.read(cx, folder) {
            if !all.contains(&bookmark) {
                all.push(bookmark);
            }
        }
        Self { all, changes: 1, file }
    }
    /// Writes them once nothing changed for a while, or at once without a time.
    pub fn save(&mut self, cx: &Context, folder: &dyn Folder, now: Option<Instant>) {
        self.file.write(cx, folder, now, &self.all);
    }
    fn changed(&mut self) {
        self.changes += 1;
        self.file.changed = Some(Instant::now());
    }
    /// Goes up with every change.
    pub fn changes(&self) -> u64 {
        self.changes
    }
    /// In their order.
    pub fn all(&self) -> &[Arc<Bookmark>] {
        &self.all
    }
    /// For the list.
    pub fn elements(&self) -> Arc<[Element]> {
        elements(&self.all)
    }
    /// Whether there is none.
    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }
    /// Whether this is bookmarked.
    pub fn contains(&self, bookmark: &Bookmark) -> bool {
        self.all.iter().any(|other| **other == *bookmark)
    }
    /// False when it was there already.
    pub fn add(&mut self, bookmark: Arc<Bookmark>) -> bool {
        if self.contains(&bookmark) {
            return false;
        }
        match config::get().bookmark_list.add_position {
            BookmarkAddPosition::Front => self.all.insert(0, bookmark),
            BookmarkAddPosition::End => self.all.push(bookmark),
        }
        self.changed();
        true
    }
    /// False when it wasn't there.
    pub fn remove(&mut self, bookmark: &Bookmark) -> bool {
        let Some(at) = self.all.iter().position(|other| **other == *bookmark) else { return false };
        self.all.remove(at);
        self.changed();
        true
    }
    /// `toggleBookmark`.
    pub fn toggle(&mut self, bookmark: Arc<Bookmark>) {
        if !self.remove(&bookmark) {
            self.add(bookmark);
        }
    }
    /// `moveBookmark`: to another place.
    pub fn move_to(&mut self, bookmark: &Bookmark, to: usize) {
        let Some(from) = self.all.iter().position(|other| **other == *bookmark) else { return };
        if from == to || to >= self.all.len() {
            return;
        }
        let moved = self.all.remove(from);
        self.all.insert(to, moved);
        self.changed();
    }
    /// `getMatchingBookmark`: the bookmark of this recipe.
    pub fn of_recipe(&self, cx: &Context, page: &Identifier, recipe: &AnyRecipe) -> Option<&Arc<Bookmark>> {
        self.all.iter().find(|bookmark| bookmark.is_recipe(cx, page, recipe))
    }
}

/// What the player kept, and what they looked up.
pub struct Shelf {
    /// The bookmarks.
    pub bookmarks: Bookmarks,
    /// What was looked up.
    pub history: History,
}

/// `LookupHistory`: what the player looked up, the newest first.
pub struct History {
    all: Vec<Arc<Bookmark>>,
    changes: u64,
    file: File,
}

impl History {
    /// That of a world.
    pub fn load(cx: &Context, folder: &dyn Folder, world: Option<&str>) -> Self {
        let file = File { name: world.map(|world| format!("{world}/lookupHistory.json")), version: 1, kind: "lookup history", changed: None };
        let mut history = Self { all: file.read(cx, folder), changes: 1, file };
        history.trim();
        history
    }
    /// Drops the oldest above the most there may be. The setting can change.
    pub fn trim(&mut self) {
        let most = config::get().lookups.history_size.max(0) as usize;
        if self.all.len() > most {
            self.all.truncate(most);
            self.changed();
        }
    }
    fn changed(&mut self) {
        self.changes += 1;
        self.file.changed = Some(Instant::now());
    }
    /// Writes it once nothing changed for a while, or at once without a time.
    pub fn save(&mut self, cx: &Context, folder: &dyn Folder, now: Option<Instant>) {
        self.file.write(cx, folder, now, &self.all);
    }
    /// Goes up with every change.
    pub fn changes(&self) -> u64 {
        self.changes
    }
    /// For the list.
    pub fn elements(&self) -> Arc<[Element]> {
        elements(&self.all)
    }
    /// Puts it first.
    pub fn add(&mut self, bookmark: Arc<Bookmark>) {
        if let Some(at) = self.all.iter().position(|other| **other == *bookmark) {
            self.all.remove(at);
        }
        self.all.insert(0, bookmark);
        let most = config::get().lookups.history_size.max(0) as usize;
        if self.all.len() > most {
            self.all.pop();
        }
        self.changed();
    }
}

/// `HideMode`: how much is hidden with an ingredient.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HideMode {
    /// Only itself.
    Single,
    /// Every version of it.
    Wildcard,
}

const HIDDEN_FILE: &str = "jei/blacklist.json";

/// What the player hid from the list.
#[derive(Default)]
struct Hidden {
    uids: HashMap<Uid, usize>,
    /// In the order they were hidden.
    all: Vec<Option<(HideMode, TypedIngredient)>>,
}

impl Hidden {
    /// True when it is new.
    fn add(&mut self, cx: &Context, ingredient: &TypedIngredient, mode: HideMode) -> bool {
        let [single, wildcard] = uids(cx, ingredient);
        let mode = if single == wildcard { HideMode::Wildcard } else { mode };
        let uid = if mode == HideMode::Single { single } else { wildcard };
        let kept = Some((mode, ingredient.clone()));
        if let Some(at) = self.uids.get(&uid) {
            self.all[*at] = kept;
            return false;
        }
        self.uids.insert(uid, self.all.len());
        self.all.push(kept);
        true
    }
    fn write(&self, cx: &Context) -> String {
        write_array(
            2,
            self.all.iter().flatten().filter_map(|(mode, ingredient)| {
                let mode = if *mode == HideMode::Single { "SINGLE" } else { "WILDCARD" };
                Some(Value::Object(Map::from_iter([("hide_mode".to_owned(), mode.into()), ("ingredient".to_owned(), Value::Object(cx.jei.ingredients().to_json(cx.host, ingredient)?))])))
            }),
        )
    }
}

fn uids(cx: &Context, ingredient: &TypedIngredient) -> [Uid; 2] {
    let all = cx.jei.ingredients();
    [all.uid(cx.host, ingredient, UidContext::Ingredient), all.grouping_uid(cx.host, ingredient)]
}

/// `EditModeConfig`.
#[derive(Clone, Default)]
pub struct HideList(Arc<Mutex<Hidden>>);

impl HideList {
    fn lock(&self) -> std::sync::MutexGuard<'_, Hidden> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// Reads the file, or makes it.
    pub fn load(cx: &Context, folder: &dyn Folder) -> Self {
        let list = Self::default();
        match folder.read(HIDDEN_FILE) {
            None => {
                folder.write(HIDDEN_FILE, &list.lock().write(cx));
            }
            Some(text) => match read_array(2, &text) {
                Err(error) => crate::log::error(format_args!("Failed to load blacklist from file {HIDDEN_FILE}: {error}")),
                Ok(lines) => {
                    for line in lines {
                        let mode = match line.get("hide_mode").and_then(Value::as_str) {
                            Some("SINGLE") => Some(HideMode::Single),
                            Some("WILDCARD") => Some(HideMode::Wildcard),
                            _ => None,
                        };
                        match mode.zip(line.get("ingredient").and_then(|value| cx.jei.ingredients().from_json(cx.host, value))) {
                            Some((mode, ingredient)) => {
                                list.lock().add(cx, &ingredient, mode);
                            }
                            None => crate::log::error(format_args!("Encountered an error when loading the blacklist from json: {line}")),
                        }
                    }
                }
            },
        }
        list
    }
    /// Hides it. True when it wasn't hidden that way.
    pub fn hide(&self, cx: &Context, folder: &dyn Folder, ingredient: &TypedIngredient, mode: HideMode) -> bool {
        let mut hidden = self.lock();
        let new = hidden.add(cx, ingredient, mode);
        if new {
            folder.write(HIDDEN_FILE, &hidden.write(cx));
        }
        new
    }
    /// Shows it again. True when it was hidden that way.
    pub fn show(&self, cx: &Context, folder: &dyn Folder, ingredient: &TypedIngredient, mode: HideMode) -> bool {
        let [single, wildcard] = uids(cx, ingredient);
        let mut hidden = self.lock();
        let Some(at) = hidden.uids.remove(if mode == HideMode::Single { &single } else { &wildcard }) else { return false };
        hidden.all[at] = None;
        folder.write(HIDDEN_FILE, &hidden.write(cx));
        true
    }
    /// How it is hidden: itself, and every version of it.
    pub fn modes(&self, cx: &Context, ingredient: &TypedIngredient) -> [bool; 2] {
        let hidden = self.lock();
        uids(cx, ingredient).map(|uid| hidden.uids.contains_key(&uid))
    }
    /// Whether one of these is hidden.
    pub fn has(&self, uid: &Uid, group: &Uid) -> bool {
        let hidden = self.lock();
        !hidden.uids.is_empty() && (hidden.uids.contains_key(uid) || hidden.uids.contains_key(group))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::file::pretend::Files;
    use crate::testing::*;

    #[test]
    fn names_of_folders() {
        let on = |address: &str| world_folder(&ClientServer { name: None, address: Some(address.into()), integrated_local: false, save_folder: None }).unwrap();
        assert_eq!(on("Play.Example.com"), "jei/world/server/play_example_com");
        assert_eq!(on("play.example.com:25566"), "jei/world/server/play_example_com 25566");
        assert_eq!(on("play.example.com:25565"), "jei/world/server/play_example_com");
        assert_eq!(on("[2001:db8::1]"), "jei/world/server/2001_db8__1");
        assert_eq!(folder_name("Test/123\\456"), "Test_123_456");
        assert_eq!(folder_name("Test:123*456?789\"abc<def>ghi|jkl"), "Test_123_456_789_abc_def_ghi_jkl");
        assert_eq!(folder_name("CON"), "_CON_");
        assert_eq!(folder_name(" "), "_");
    }

    fn kept(cx: &Context, text: &'static str) -> Arc<Bookmark> {
        Arc::new(Bookmark::of(cx, &word(text)))
    }
    fn names(all: &[Element]) -> Vec<&'static str> {
        all.iter().map(|element| read(&element.ingredient)).collect()
    }

    #[test]
    fn bookmarks_come_back_in_their_order() {
        let _turn = settings(|_| {});
        let jei = jei();
        let cx = Context { host: &Player, jei: &jei };
        let folder = Files::default();
        let mut list = Bookmarks::load(&cx, &folder, Some("here"));
        for text in ["a", "b", "c", "a"] {
            list.add(kept(&cx, text));
        }
        list.move_to(&kept(&cx, "c"), 0);
        assert_eq!(names(&list.elements()), ["c", "a", "b"]);
        list.save(&cx, &folder, Some(Instant::now()));
        assert!(!folder.has("here/bookmarks.json"), "only after five seconds");
        list.save(&cx, &folder, None);
        assert_eq!(names(&Bookmarks::load(&cx, &folder, Some("here")).elements()), ["c", "a", "b"]);
        assert!(folder.text("here/bookmarks.json").starts_with("[\n  {\"version\":3},\n  {"));
        list.toggle(kept(&cx, "a"));
        assert_eq!(names(&list.elements()), ["c", "b"]);
    }

    #[test]
    fn the_history_keeps_the_newest() {
        let _turn = settings(|config| config.lookups.history_size = 2);
        let jei = jei();
        let cx = Context { host: &Player, jei: &jei };
        let mut history = History::load(&cx, &Files::default(), None);
        for text in ["a", "b", "a", "c"] {
            history.add(kept(&cx, text));
        }
        assert_eq!(names(&history.elements()), ["c", "a"]);
    }

    #[test]
    fn hidden_things_stay_hidden() {
        let jei = jei();
        let cx = Context { host: &Player, jei: &jei };
        let folder = Files::default();
        let list = HideList::load(&cx, &folder);
        assert_eq!(folder.text(HIDDEN_FILE), "[\n  {\"version\":2}\n]");
        assert!(list.hide(&cx, &folder, &word("a"), HideMode::Single));
        assert!(!list.hide(&cx, &folder, &word("a"), HideMode::Wildcard), "a word has no other versions");
        let again = HideList::load(&cx, &folder);
        assert_eq!(again.modes(&cx, &word("a")), [true, true]);
        assert!(again.show(&cx, &folder, &word("a"), HideMode::Single));
        assert_eq!(HideList::load(&cx, &folder).modes(&cx, &word("a")), [false, false]);
    }
}
