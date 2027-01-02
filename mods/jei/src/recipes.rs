//! Every recipe page and every recipe, and finding them: `IRecipeManager`, with JEI's
//! `RecipeManagerInternal`, `PluginManager` and `RecipeIngredientRoleMap` in it.
use mod_api::serde_json::{Value, json};
use crate::api::*;
use crate::config::file::Shared;
use crate::config::sorting::{Snapshot, Sorting};
use crate::ingredients::SlotIngredient;
use crate::log;
use mod_api::Identifier;
use std::any::Any;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::{Duration, Instant};

/// A place where recipes of a page are made: puts one or more ingredients in a slot. More than one
/// show one after another.
pub type Station = Arc<dyn Fn(&mut SlotBuilder) + Send + Sync>;

/// The roles by which recipes are found.
const ROLES: [Role; 3] = [Role::Input, Role::Output, Role::CraftingStation];

type Key = (IngredientType, Uid);

/// The recipes with an ingredient, as their numbers in [`Found::recipes`].
#[derive(Default)]
struct Matches {
    /// Only for exactly this one.
    exact: Vec<u32>,
    /// For every version of it.
    group: Vec<u32>,
}

/// When two recipes are the same one.
#[derive(Clone, PartialEq, Eq, Hash)]
enum Same {
    Name(Identifier),
    Place(usize),
}

fn place(recipe: &AnyRecipe) -> usize {
    Arc::as_ptr(recipe).cast::<()>() as usize
}

/// The recipes of a page.
#[derive(Default)]
struct Found {
    recipes: Vec<AnyRecipe>,
    by_role: [HashMap<Key, Matches>; ROLES.len()],
    /// Of every recipe here. None: it has no links.
    links: HashMap<usize, Option<Arc<[FocusLink]>>>,
    /// Kept as well, so that nothing else comes at the same place.
    hidden: HashMap<usize, AnyRecipe>,
}

/// A page, and what belongs to it (`RecipeTypeData`).
struct Page {
    uid: Identifier,
    category: Arc<dyn AnyCategory>,
    stations: Vec<Station>,
    station_uids: HashSet<Key>,
    decorators: RwLock<Vec<Arc<dyn AnyDecorator>>>,
    found: RwLock<Found>,
}


impl Page {
    fn same(&self, recipe: &AnyRecipe) -> Same {
        self.category.equality_id(recipe).map_or_else(|| Same::Place(place(recipe)), Same::Name)
    }
    fn distinct(&self, recipes: Vec<AnyRecipe>) -> Vec<AnyRecipe> {
        let mut seen = HashSet::new();
        recipes.into_iter().filter(|recipe| seen.insert(self.same(recipe))).collect()
    }
    /// `InternalRecipeManagerPlugin.getRecipes`.
    fn recipes(&self, cx: &Context, focus: Option<&Focus>) -> Vec<AnyRecipe> {
        let Some(focus) = focus else { return self.found.read().unwrap_or_else(PoisonError::into_inner).recipes.clone() };
        let Some(role) = ROLES.iter().position(|role| *role == focus.role) else { return Vec::new() };
        let (exact, group) = keys(cx, &focus.value);
        let found = self.found.read().unwrap_or_else(PoisonError::into_inner);
        let by_role = &found.by_role[role];
        let exact_matches = by_role.get(&exact).map_or(&[][..], |matches| &matches.exact);
        let group_matches = by_role.get(&group).map_or(&[][..], |matches| &matches.group);
        let mut out: Vec<_> = exact_matches.iter().chain(group_matches).map(|at| found.recipes[*at as usize].clone()).collect();
        if focus.role == Role::CraftingStation && self.station_uids.contains(&exact) {
            out.extend(found.recipes.iter().cloned());
        }
        out
    }
    fn has(&self, focus: Role, exact: &Key, group: &Key) -> bool {
        let Some(role) = ROLES.iter().position(|role| *role == focus) else { return false };
        let found = self.found.read().unwrap_or_else(PoisonError::into_inner);
        let by_role = &found.by_role[role];
        by_role.get(exact).is_some_and(|matches| !matches.exact.is_empty())
            || by_role.get(group).is_some_and(|matches| !matches.group.is_empty())
            || focus == Role::CraftingStation && self.station_uids.contains(exact)
    }
}

fn keys(cx: &Context, ingredient: &TypedIngredient) -> (Key, Key) {
    let ty = ingredient.ty();
    let all = cx.jei.ingredients();
    ((ty.clone(), all.uid(cx.host, ingredient, UidContext::Recipe)), (ty, all.grouping_uid(cx.host, ingredient)))
}

/// Everything about recipes.
pub struct Recipes {
    pages: Vec<Arc<Page>>,
    by_uid: HashMap<Identifier, usize>,
    names: Vec<String>,
    plugins: RwLock<Vec<Arc<dyn RecipePlugin>>>,
    hidden_pages: RwLock<HashSet<Identifier>>,
    sorting: Arc<Sorting>,
    order: Mutex<Option<(u64, Arc<Snapshot>)>>,
    /// The pages to show when nothing was looked up.
    all_visible: Mutex<Option<(u64, Vec<usize>)>>,
}

impl Recipes {
    /// The pages in the order they were signed up, and where the recipes of each are made.
    pub(crate) fn new(cx: &Context, categories: Vec<Arc<dyn AnyCategory>>, mut stations: HashMap<Identifier, Vec<Station>>, sorting: Arc<Sorting>) -> Self {
        let mut pages = Vec::new();
        let mut by_uid = HashMap::new();
        for category in categories {
            let uid = category.uid();
            if by_uid.contains_key(&uid) {
                log::error(format_args!("A recipe category with uid \"{uid}\" has already been registered."));
                continue;
            }
            let stations = stations.remove(&uid).unwrap_or_default();
            let station_uids = stations.iter().flat_map(|station| resolve(cx, station)).map(|ingredient| keys(cx, &ingredient).0).collect();
            by_uid.insert(uid.clone(), pages.len());
            pages.push(Arc::new(Page { uid, category, stations, station_uids, decorators: RwLock::default(), found: RwLock::default() }));
        }
        let names = pages.iter().map(|page| page.uid.to_string()).collect();
        Self { pages, by_uid, names, plugins: RwLock::default(), hidden_pages: RwLock::default(), sorting, order: Mutex::default(), all_visible: Mutex::default() }
    }

    fn find(&self, uid: &Identifier) -> Option<&Arc<Page>> {
        self.by_uid.get(uid).map(|at| &self.pages[*at])
    }
    fn page(&self, uid: &Identifier) -> &Arc<Page> {
        self.find(uid).unwrap_or_else(|| panic!("There is no recipe category registered for: {uid}\nA recipe category must be registered in order to use this recipe type."))
    }
    pub(crate) fn forget_visible(&self) {
        *self.all_visible.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    pub(crate) fn add_plugin(&self, plugin: Arc<dyn RecipePlugin>) {
        self.plugins.write().unwrap_or_else(PoisonError::into_inner).push(plugin);
        self.forget_visible();
    }
    pub(crate) fn add_decorator(&self, page: &Identifier, decorator: Arc<dyn AnyDecorator>) {
        match self.find(page) {
            Some(page) => page.decorators.write().unwrap_or_else(PoisonError::into_inner).push(decorator),
            None => log::error(format_args!("A recipe category decorator is for a category that isn't there: {page}")),
        }
    }

    /// `addRecipes`: more recipes of a page. Those that the page can't show are left out.
    pub fn add<T: Any + Send + Sync>(&self, cx: &Context, page: &RecipeType<T>, recipes: impl IntoIterator<Item = T>) {
        self.add_any(cx, page.uid(), recipes.into_iter().map(|recipe| Arc::new(recipe) as AnyRecipe).collect());
    }
    /// The same for recipes of any kind.
    pub fn add_any(&self, cx: &Context, page: &Identifier, recipes: Vec<AnyRecipe>) {
        let page = self.page(page);
        let mut added = Vec::with_capacity(recipes.len());
        for recipe in recipes {
            if page.found.read().unwrap_or_else(PoisonError::into_inner).hidden.contains_key(&place(&recipe)) {
                continue;
            }
            let ready = log::guard(
                || format!("Found a broken recipe, failed to addRecipe: {}", describe(&*page.category, &recipe)),
                || {
                    page.category.is_handled(cx, &recipe).then(|| {
                        let ingredients = RecipeIngredients::collect(cx, &*page.category, &recipe, &ROLES);
                        (index(cx, &ingredients), ingredients.links)
                    })
                },
            );
            if let Some(Some((uids, links))) = ready {
                added.push((recipe, uids, links));
            }
        }
        if added.is_empty() {
            return;
        }
        let mut found = page.found.write().unwrap_or_else(PoisonError::into_inner);
        for (recipe, uids, links) in added {
            let at = found.recipes.len() as u32;
            for (role, uids) in uids.into_iter().enumerate() {
                for (key, group) in uids {
                    let matches = found.by_role[role].entry(key).or_default();
                    if group { &mut matches.group } else { &mut matches.exact }.push(at);
                }
            }
            found.links.insert(place(&recipe), (!links.is_empty()).then(|| links.into()));
            found.recipes.push(recipe);
        }
        drop(found);
        self.forget_visible();
    }

    /// `hideRecipes`.
    pub fn hide(&self, page: &Identifier, recipes: &[AnyRecipe]) {
        self.page(page).found.write().unwrap_or_else(PoisonError::into_inner).hidden.extend(recipes.iter().map(|recipe| (place(recipe), recipe.clone())));
        self.forget_visible();
    }
    /// `unhideRecipes`.
    pub fn unhide(&self, page: &Identifier, recipes: &[AnyRecipe]) {
        let mut found = self.page(page).found.write().unwrap_or_else(PoisonError::into_inner);
        for recipe in recipes {
            found.hidden.remove(&place(recipe));
        }
        drop(found);
        self.forget_visible();
    }
    /// `hideRecipeCategory`.
    pub fn hide_page(&self, page: &Identifier) {
        self.hidden_pages.write().unwrap_or_else(PoisonError::into_inner).insert(page.clone());
        self.forget_visible();
    }
    /// `unhideRecipeCategory`.
    pub fn unhide_page(&self, page: &Identifier) {
        self.page(page);
        self.hidden_pages.write().unwrap_or_else(PoisonError::into_inner).remove(page);
        self.forget_visible();
    }

    /// The order of the pages that the player chose.
    pub(crate) fn order(&self, cx: &Context) -> Arc<Snapshot> {
        let changes = self.sorting.changes();
        let mut order = self.order.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((at, order)) = &*order
            && *at == changes
        {
            return order.clone();
        }
        let now = self.sorting.snapshot(&Shared(cx.host), &self.names);
        *order = Some((changes, now.clone()));
        now
    }

    /// `getRecipeCategory`.
    pub fn category(&self, page: &Identifier) -> Option<&Arc<dyn AnyCategory>> {
        self.find(page).map(|page| &page.category)
    }

    /// `createRecipeCategoryLookup`: the pages with something to show, in the player's order. `only`
    /// limits them to these pages, and `focuses` to those with a recipe for them.
    pub fn categories(&self, cx: &Context, only: &[Identifier], focuses: &FocusGroup, include_hidden: bool) -> Vec<Arc<dyn AnyCategory>> {
        self.pages_for(cx, only, focuses, include_hidden).into_iter().map(|at| self.pages[at].category.clone()).collect()
    }
    fn pages_for(&self, cx: &Context, only: &[Identifier], focuses: &FocusGroup, include_hidden: bool) -> Vec<usize> {
        let keep = only.is_empty() && focuses.is_empty() && !include_hidden;
        let changes = self.sorting.changes();
        if keep
            && let Some((at, pages)) = &*self.all_visible.lock().unwrap_or_else(PoisonError::into_inner)
            && *at == changes
        {
            return pages.clone();
        }
        let number = |uid: &Identifier| {
            self.page(uid);
            self.by_uid[uid]
        };
        let only: Vec<usize> = only.iter().map(number).collect();
        let mut pages: Vec<usize> = if focuses.is_empty() {
            if only.is_empty() { (0..self.pages.len()).collect() } else { only }
        } else {
            let mut pages = Vec::new();
            for focus in focuses.all() {
                let (exact, group) = keys(cx, &focus.value);
                pages.extend((0..self.pages.len()).filter(|at| self.pages[*at].has(focus.role, &exact, &group)));
            }
            pages.extend(self.ask(focuses, |plugin, focus| focus.map(|focus| plugin.recipe_types(cx, focus)).unwrap_or_default()).iter().map(number));
            pages.retain(|page| only.is_empty() || only.contains(page));
            pages
        };
        let mut seen = HashSet::new();
        pages.retain(|page| seen.insert(*page) && (include_hidden || !self.is_page_hidden(cx, &self.pages[*page], focuses)));
        let order = self.order(cx);
        pages.sort_by(|a, b| order.compare(&self.names[*a], &self.names[*b]));
        if keep {
            *self.all_visible.lock().unwrap_or_else(PoisonError::into_inner) = Some((changes, pages.clone()));
        }
        pages
    }
    fn is_type_hidden(&self, cx: &Context, page: &Page) -> bool {
        self.hidden_pages.read().unwrap_or_else(PoisonError::into_inner).contains(&page.uid) || !self.order(cx).is_visible(&page.uid.to_string())
    }
    /// `isCategoryHidden`.
    fn is_page_hidden(&self, cx: &Context, page: &Page, focuses: &FocusGroup) -> bool {
        self.is_type_hidden(cx, page)
            || !page.stations.is_empty() && !page.stations.iter().any(|station| resolve(cx, station).iter().any(|ingredient| shown(cx, ingredient)))
            || !self.lookup_all(cx, page, focuses).into_iter().any(|recipe| self.is_shown(cx, page, &recipe, focuses))
    }

    /// Asks every plugin for every focus. One that fails isn't asked again.
    fn ask<T>(&self, focuses: &FocusGroup, question: impl Fn(&dyn RecipePlugin, Option<&Focus>) -> Vec<T>) -> Vec<T> {
        let plugins = self.plugins.read().unwrap_or_else(PoisonError::into_inner).clone();
        let mut out = Vec::new();
        for plugin in plugins {
            let focuses: Vec<Option<&Focus>> = if focuses.is_empty() { vec![None] } else { focuses.all().iter().map(Some).collect() };
            for focus in focuses {
                let start = Instant::now();
                let name = || log::guard(|| "a plugin without a name".into(), || plugin.name()).unwrap_or_default();
                match log::guard(|| format!("Recipe registry plugin crashed, it is being disabled: {}", name()), || question(&*plugin, focus)) {
                    Some(found) => out.extend(found),
                    None => {
                        self.plugins.write().unwrap_or_else(PoisonError::into_inner).retain(|other| !Arc::ptr_eq(other, &plugin));
                        break;
                    }
                }
                if start.elapsed() > Duration::from_millis(10) {
                    log::warn(format_args!("Recipe registry plugin is slow, took {:?}. {}", start.elapsed(), name()));
                }
            }
        }
        out
    }
    /// The recipes of a page for these focuses, except those that a mod hid.
    fn lookup_all(&self, cx: &Context, page: &Page, focuses: &FocusGroup) -> Vec<AnyRecipe> {
        let mut recipes = self.lookup_hidden(cx, page, focuses);
        let found = page.found.read().unwrap_or_else(PoisonError::into_inner);
        if !found.hidden.is_empty() {
            recipes.retain(|recipe| !found.hidden.contains_key(&place(recipe)));
        }
        recipes
    }
    fn lookup_hidden(&self, cx: &Context, page: &Page, focuses: &FocusGroup) -> Vec<AnyRecipe> {
        let mut recipes = Vec::new();
        if focuses.is_empty() {
            recipes = page.recipes(cx, None);
        } else {
            for focus in focuses.all() {
                recipes.extend(page.recipes(cx, Some(focus)));
            }
        }
        recipes.extend(self.ask(focuses, |plugin, focus| plugin.recipes(cx, &page.uid, focus)));
        page.distinct(recipes)
    }

    /// `createRecipeLookup`: the recipes of a page, all or only those for `focuses`.
    pub fn lookup_any(&self, cx: &Context, page: &Identifier, focuses: &FocusGroup, include_hidden: bool) -> Vec<AnyRecipe> {
        let page = self.page(page);
        if include_hidden {
            return self.lookup_hidden(cx, page, focuses);
        }
        if self.is_type_hidden(cx, page) {
            return Vec::new();
        }
        let mut recipes = self.lookup_all(cx, page, focuses);
        recipes.retain(|recipe| self.is_shown(cx, page, recipe, focuses));
        recipes
    }
    /// The same for a page that is known.
    pub fn lookup<T: Any + Send + Sync>(&self, cx: &Context, page: &RecipeType<T>, focuses: &FocusGroup, include_hidden: bool) -> Vec<Arc<T>> {
        self.lookup_any(cx, page.uid(), focuses, include_hidden).into_iter().filter_map(|recipe| recipe.downcast().ok()).collect()
    }

    /// Whether something of it is left to show, after what the player and other mods hid.
    fn is_shown(&self, cx: &Context, page: &Page, recipe: &AnyRecipe, focuses: &FocusGroup) -> bool {
        let known = page.found.read().unwrap_or_else(PoisonError::into_inner).links.get(&place(recipe)).cloned();
        let links = match known {
            Some(None) => return true,
            Some(Some(links)) => links,
            // One that a plugin found.
            None => RecipeIngredients::collect(cx, &*page.category, recipe, &ROLES).links.into(),
        };
        links.iter().all(|link| link.visible(cx, focuses).is_some())
    }
    /// `isRecipeVisible`.
    pub fn is_visible(&self, cx: &Context, page: &Identifier, recipe: &AnyRecipe, focuses: &FocusGroup) -> bool {
        let page = self.page(page);
        !page.found.read().unwrap_or_else(PoisonError::into_inner).hidden.contains_key(&place(recipe)) && self.is_shown(cx, page, recipe, focuses)
    }

    /// `createCraftingStationLookup().getGroups()`: the places to craft, one for each slot.
    pub fn station_groups(&self, cx: &Context, page: &Identifier, include_hidden: bool) -> Vec<Station> {
        let stations = self.page(page).stations.iter();
        stations.filter(|station| include_hidden || resolve(cx, station).iter().any(|ingredient| shown(cx, ingredient))).cloned().collect()
    }
    /// `createCraftingStationLookup().get()`: everything the recipes of a page can be made with.
    pub fn stations(&self, cx: &Context, page: &Identifier, include_hidden: bool) -> Vec<TypedIngredient> {
        let all = self.page(page).stations.iter().flat_map(|station| resolve(cx, station));
        all.filter(|ingredient| include_hidden || shown(cx, ingredient)).collect()
    }
    /// `RecipeCategoryIconUtil`: the picture of a page. Without one of its own that is where it is
    /// made, and otherwise the first two letters of its name.
    pub fn icon(&self, cx: &Context, page: &Identifier) -> Option<Picture> {
        let category = self.category(page)?;
        Some(category.icon().or_else(|| self.stations(cx, page, false).into_iter().next().map(ingredient_picture)).unwrap_or_else(|| {
            let name = string_of(cx.host, &category.title());
            let letters: String = name.chars().take(2).collect();
            Arc::new(TextPicture::new(mod_api::Text::literal(&letters), 16, 16, crate::gui::colors::get(crate::gui::colors::GuiColor::CategoryIconText)))
        }))
    }
    /// `IRecipeManagerPluginHelper.isCraftingStation`: whether a place to craft for this page was
    /// looked up.
    pub fn is_station(&self, cx: &Context, page: &Identifier, focus: &Focus) -> bool {
        focus.role == Role::CraftingStation && self.find(page).is_some_and(|page| page.station_uids.contains(&keys(cx, &focus.value).0))
    }

    /// `createRecipeLayoutDrawable`: the recipe on the screen, or none when nothing of it is left to show.
    pub fn layout(&self, cx: &Context, page: &Identifier, recipe: &AnyRecipe, focuses: &FocusGroup) -> Option<RecipeLayout> {
        let page = self.page(page);
        let (background, padding) = RecipeLayout::background_of(&*page.category);
        self.layout_with(cx, page, recipe, focuses, background, padding)
    }
    fn layout_with(&self, cx: &Context, page: &Page, recipe: &AnyRecipe, focuses: &FocusGroup, background: Option<Scalable>, padding: i32) -> Option<RecipeLayout> {
        let decorators = page.decorators.read().unwrap_or_else(PoisonError::into_inner).clone();
        RecipeLayout::new(cx, &page.category, decorators, recipe, focuses, background, padding)
    }
    /// The same with another box around it.
    pub fn layout_on(&self, cx: &Context, page: &Identifier, recipe: &AnyRecipe, focuses: &FocusGroup, background: Scalable, padding: i32) -> Option<RecipeLayout> {
        self.layout_with(cx, self.page(page), recipe, focuses, Some(background), padding)
    }
    /// `createRecipeLayoutDrawableOrShowError`.
    pub fn layout_or_error(&self, cx: &Context, page: &Identifier, recipe: &AnyRecipe, focuses: &FocusGroup) -> RecipeLayout {
        self.layout(cx, page, recipe, focuses).unwrap_or_else(|| {
            let page = self.page(page);
            let (background, padding) = RecipeLayout::background_of(&*page.category);
            RecipeLayout::crashed(cx, &page.category, recipe, background, padding)
        })
    }
    /// `createRecipeSlotDrawable`: one slot on its own, that shows its ingredients one after another.
    /// `offset` is how many of them later it begins.
    pub fn slot(&self, cx: &Context, role: Role, offset: usize, fill: impl FnOnce(&mut SlotBuilder)) -> RecipeSlot {
        let mut slot = SlotBuilder::new(*cx, 0, role, true);
        fill(&mut slot);
        slot.build(&Default::default(), &FocusGroup::EMPTY, Cycler::clock(offset))
    }
    /// `getRecipeIngredients`: what a recipe has, by what it does.
    pub fn ingredients(&self, cx: &Context, page: &Identifier, recipe: &AnyRecipe, roles: &[Role]) -> RecipeIngredients {
        RecipeIngredients::collect(cx, &*self.page(page).category, recipe, roles)
    }
    /// How a recipe of any page is written: the page's own way, or else `getSlowRecipeCategoryCodec`, by its
    /// name and what it makes (or uses, when it makes nothing). None when it has no name.
    pub fn to_json(&self, cx: &Context, page: &Identifier, recipe: &AnyRecipe) -> Option<Value> {
        let category = &self.find(page)?.category;
        if let Some(own) = category.to_json(cx, recipe) {
            return Some(own);
        }
        let id = category.identifier(recipe)?;
        let has = self.ingredients(cx, page, recipe, &[Role::Input, Role::Output]);
        let (role, ingredient) = [Role::Output, Role::Input].into_iter().find_map(|role| Some((role, has.of(role).next()?)))?;
        Some(json!({"registryId": id.to_string(), "ingredient": cx.jei.ingredients().to_json(cx.host, ingredient)?, "ingredient_role": role.name()}))
    }
    /// The recipe that [`to_json`](Self::to_json) wrote, when it is still there.
    pub fn from_json(&self, cx: &Context, page: &Identifier, value: &Value) -> Option<AnyRecipe> {
        let category = &self.find(page)?.category;
        if let Some(own) = category.from_json(cx, value) {
            return Some(own);
        }
        let id = value.get("registryId")?.as_str()?;
        let role = Role::named(value.get("ingredient_role")?.as_str()?)?;
        let ingredient = cx.jei.ingredients().from_json(cx.host, value.get("ingredient")?)?;
        let recipes = self.lookup_any(cx, page, &Focus::new(role, ingredient).into(), false);
        let named = |name: &str| recipes.iter().find(|recipe| category.identifier(recipe).is_some_and(|own| own.to_string() == name)).cloned();
        // Older versions of JEI left out the slash in the names of made-up recipes.
        named(id).or_else(|| id.split_once(':').filter(|(_, path)| !path.starts_with('/')).and_then(|(space, path)| named(&format!("{space}:/{path}"))))
    }
}

/// Whether the player can see it in recipes.
fn shown(cx: &Context, ingredient: &TypedIngredient) -> bool {
    cx.jei.ingredients().is_visible(cx, ingredient, UidContext::Recipe)
}

/// `resolveCraftingStation`: one of everything a place to craft stands for.
fn resolve(cx: &Context, station: &Station) -> Vec<TypedIngredient> {
    let mut slot = SlotBuilder::new(*cx, 0, Role::CraftingStation, true);
    station(&mut slot);
    slot.all.iter().flatten().map(|slot| cx.jei.ingredients().normalize(&slot.ingredient)).collect()
}

/// Under which ingredients a recipe is found, for each role, and whether for every version of one.
fn index(cx: &Context, ingredients: &RecipeIngredients) -> [Vec<(Key, bool)>; ROLES.len()] {
    let mut out: [Vec<(Key, bool)>; ROLES.len()] = Default::default();
    let mut seen = HashSet::new();
    for (role, slot) in &ingredients.slots {
        let Some(role) = ROLES.iter().position(|other| other == role) else { continue };
        let SlotIngredient { ingredient, data } = slot;
        let group = data.as_ref().is_some_and(|data| data.info.all_subtypes());
        let all = cx.jei.ingredients();
        let uid = if group { all.grouping_uid(cx.host, ingredient) } else { all.uid(cx.host, ingredient, UidContext::Recipe) };
        let key = (ingredient.ty(), uid);
        if seen.insert((role, key.clone(), group)) {
            out[role].push((key, group));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    //! The cases of JEI's own `InternalRecipeManagerPluginTest`, and a few of ours.
    use super::*;
    use crate::testing::{Player, jei, word};
    use mod_api::Text;

    /// A recipe: which words it has in which role.
    type Words = Vec<(Role, &'static str)>;
    struct WordPage(&'static str);
    impl RecipeCategory for WordPage {
        type Recipe = Words;
        fn recipe_type(&self) -> RecipeType<Words> {
            page(self.0)
        }
        fn title(&self) -> Text {
            Text::literal(self.0)
        }
        fn width(&self) -> i32 {
            100
        }
        fn height(&self) -> i32 {
            20
        }
        fn icon(&self) -> Option<Picture> {
            None
        }
        fn set_recipe(&self, _: &Context, builder: &mut LayoutBuilder, recipe: &Words, _: &FocusGroup) {
            let mut slots = Vec::new();
            for (role, name) in recipe {
                assert_ne!(*name, "broken");
                slots.push(builder.slot(*role).add(word(name)).id());
            }
            builder.link(&slots);
        }
        fn is_handled(&self, _: &Context, recipe: &Words) -> bool {
            !recipe.is_empty()
        }
        fn identifier(&self, recipe: &Words) -> Option<Identifier> {
            Identifier::parse(&format!("test:/{}", recipe.last()?.1)).ok()
        }
    }
    fn page(name: &str) -> RecipeType<Words> {
        RecipeType::new(Identifier::parse(&format!("test:{name}")).unwrap())
    }
    fn uid(name: &str) -> Identifier {
        page(name).uid().clone()
    }
    /// JEI with these pages, that are ordered by name, and what they are made with.
    fn with(pages: &[&'static str], stations: &[(&'static str, &'static str)]) -> Jei {
        let jei = jei();
        let cx = Context { host: &Player, jei: &jei };
        let mut places: HashMap<Identifier, Vec<Station>> = HashMap::new();
        for (page, name) in stations {
            let name = *name;
            places.entry(uid(page)).or_default().push(Arc::new(move |slot| {
                slot.add(word(name));
            }));
        }
        let categories = pages.iter().map(|name| Arc::new(WordPage(name)) as Arc<dyn AnyCategory>).collect();
        let recipes = Recipes::new(&cx, categories, places, Arc::new(Sorting::in_memory(|a, b| a.cmp(b), true)));
        jei.set_recipes(recipes);
        jei
    }
    fn found(jei: &Jei, role: Role, name: &'static str) -> Vec<Words> {
        let cx = Context { host: &Player, jei };
        jei.recipes().lookup(&cx, &page("page"), &Focus::new(role, word(name)).into(), false).iter().map(|recipe| (**recipe).clone()).collect()
    }
    fn pages(jei: &Jei, only: &[&str], roles: &[Role], hidden: bool) -> Vec<String> {
        let cx = Context { host: &Player, jei };
        let focuses = FocusGroup(roles.iter().map(|role| Focus::new(*role, word("input"))).collect());
        let only: Vec<_> = only.iter().map(|name| uid(name)).collect();
        jei.recipes().categories(&cx, &only, &focuses, hidden).iter().map(|page| page.uid().path().to_owned()).collect()
    }
    use Role::{CraftingStation, Input, Output, RenderOnly};

    /// Finds one recipe on the page "dynamic", for anything that is made or used.
    struct Dynamic;
    impl RecipePlugin for Dynamic {
        fn name(&self) -> String {
            "dynamic".into()
        }
        fn recipe_types(&self, _: &Context, focus: &Focus) -> Vec<Identifier> {
            if focus.role == CraftingStation { vec![] } else { vec![uid("dynamic")] }
        }
        fn recipes(&self, _: &Context, page: &Identifier, focus: Option<&Focus>) -> Vec<AnyRecipe> {
            if *page != uid("dynamic") || focus.is_some_and(|focus| focus.role == CraftingStation) {
                return vec![];
            }
            vec![Arc::new(vec![(Output, "made")] as Words)]
        }
    }

    #[test]
    fn pages_come_in_the_players_order() {
        let jei = with(&["gamma", "alpha", "dynamic", "beta"], &[("alpha", "input"), ("beta", "input")]);
        let cx = Context { host: &Player, jei: &jei };
        for name in ["alpha", "beta", "gamma"] {
            jei.recipes().add(&cx, &page(name), [vec![(Input, "input"), (Output, "input")]]);
        }
        jei.recipes().add_plugin(Arc::new(Dynamic));
        let files = crate::config::file::pretend::Files::default();
        let order = |names: &[&str]| jei.recipes().sorting.set(&files, &jei.recipes().names, &names.iter().map(|name| format!("test:{name}")).collect::<Vec<_>>());
        order(&["dynamic", "beta", "gamma", "alpha"]);
        let uses = [Input, CraftingStation];
        assert_eq!(pages(&jei, &[], &[Output], false), ["dynamic", "beta", "gamma", "alpha"]);
        assert_eq!(pages(&jei, &[], &uses, false), ["dynamic", "beta", "gamma", "alpha"]);
        assert_eq!(pages(&jei, &[], &[], false), ["dynamic", "beta", "gamma", "alpha"]);
        order(&["alpha", "dynamic", "beta"]);
        assert_eq!(pages(&jei, &[], &[Output], false), ["alpha", "dynamic", "beta"]);
        assert_eq!(pages(&jei, &[], &uses, false), ["alpha", "dynamic", "beta"]);
        assert_eq!(pages(&jei, &[], &[], false), ["alpha", "dynamic", "beta"]);
        assert_eq!(pages(&jei, &[], &uses, true), ["alpha", "dynamic", "beta", "gamma"]);
        assert_eq!(pages(&jei, &["beta", "dynamic"], &uses, false), ["dynamic", "beta"]);
    }

    #[test]
    fn a_place_to_craft_finds_every_recipe_once() {
        let jei = with(&["page"], &[("page", "table")]);
        let cx = Context { host: &Player, jei: &jei };
        let first = vec![(CraftingStation, "table"), (Input, "input"), (Input, "input")];
        let (second, third) = (vec![(CraftingStation, "table")], vec![(Input, "table"), (CraftingStation, "other"), (RenderOnly, "drawn")]);
        jei.recipes().add(&cx, &page("page"), [third.clone(), first.clone(), vec![], vec![(Input, "broken")], second.clone()]);
        // Those that name the table come first, then the rest of the page.
        assert_eq!(found(&jei, CraftingStation, "table"), [first.clone(), second.clone(), third.clone(), vec![(Input, "broken")]]);
        assert_eq!(found(&jei, CraftingStation, "other"), std::slice::from_ref(&third));
        assert_eq!(found(&jei, Input, "table"), std::slice::from_ref(&third));
        assert_eq!(found(&jei, Input, "input"), [first]);
        assert!(found(&jei, RenderOnly, "drawn").is_empty());
        assert!(found(&jei, Output, "table").is_empty());
        // The one that can't be shown isn't there; a broken one says so on its page.
        assert_eq!(jei.recipes().lookup_any(&cx, &uid("page"), &FocusGroup::EMPTY, true).len(), 4);
    }

    #[test]
    fn a_recipe_is_written_by_its_name() {
        let jei = with(&["page"], &[]);
        let cx = Context { host: &Player, jei: &jei };
        jei.recipes().add(&cx, &page("page"), [vec![(Input, "input"), (Output, "first")], vec![(Input, "input"), (Output, "second")], vec![(Input, "input")], vec![(RenderOnly, "drawn")]]);
        let all = jei.recipes().lookup_any(&cx, &uid("page"), &FocusGroup::EMPTY, false);
        let written: Vec<_> = all.iter().map(|recipe| jei.recipes().to_json(&cx, &uid("page"), recipe)).collect();
        let of = |id: &str, name: &'static str, role: &str| json!({"registryId": id, "ingredient": jei.ingredients().to_json(&Player, &word(name)).unwrap(), "ingredient_role": role});
        assert_eq!(written, [Some(of("test:/first", "first", "OUTPUT")), Some(of("test:/second", "second", "OUTPUT")), Some(of("test:/input", "input", "INPUT")), None]);
        let read = |value: &Value| jei.recipes().from_json(&cx, &uid("page"), value);
        for (recipe, value) in all.iter().zip(&written).filter_map(|(recipe, value)| Some((recipe, value.as_ref()?))) {
            assert!(Arc::ptr_eq(&read(value).unwrap(), recipe));
        }
        // As older versions wrote it, and one that isn't there any more.
        assert!(Arc::ptr_eq(&read(&of("test:second", "second", "OUTPUT")).unwrap(), &all[1]));
        assert!(read(&of("test:/third", "second", "OUTPUT")).is_none());
        assert!(jei.recipes().to_json(&cx, &uid("nowhere"), &all[0]).is_none());
    }

    #[test]
    fn hidden_things_hide_recipes_and_pages() {
        let jei = with(&["page", "other", "empty"], &[("other", "hidden"), ("page", "table")]);
        let cx = Context { host: &Player, jei: &jei };
        jei.recipes().add(&cx, &page("page"), [vec![(Input, "hidden")], vec![(Input, "input")]]);
        jei.recipes().add(&cx, &page("other"), [vec![(Input, "input")]]);
        assert_eq!(pages(&jei, &[], &[], false), ["page"]);
        assert_eq!(pages(&jei, &[], &[], true), ["empty", "other", "page"]);
        let recipes = jei.recipes().lookup_any(&cx, &uid("page"), &FocusGroup::EMPTY, false);
        assert_eq!(recipes.len(), 1);
        jei.recipes().hide(&uid("page"), &recipes);
        assert!(pages(&jei, &[], &[], false).is_empty());
        jei.recipes().unhide(&uid("page"), &recipes);
        assert_eq!(pages(&jei, &[], &[], false), ["page"]);
        jei.recipes().hide_page(&uid("page"));
        assert!(pages(&jei, &[], &[Input], false).is_empty());
        assert!(found(&jei, Input, "input").is_empty());
    }

    #[test]
    fn a_plugin_that_fails_is_asked_once() {
        struct Fails(Arc<std::sync::atomic::AtomicUsize>);
        impl RecipePlugin for Fails {
            fn name(&self) -> String {
                "fails".into()
            }
            fn recipe_types(&self, _: &Context, _: &Focus) -> Vec<Identifier> {
                self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                panic!("on purpose")
            }
            fn recipes(&self, _: &Context, _: &Identifier, _: Option<&Focus>) -> Vec<AnyRecipe> {
                vec![]
            }
        }
        let jei = with(&["page"], &[]);
        let asked = Arc::default();
        jei.recipes().add_plugin(Arc::new(Fails(Arc::clone(&asked))));
        assert!(pages(&jei, &[], &[Input, Output], false).is_empty());
        assert!(pages(&jei, &[], &[Input], false).is_empty());
        assert_eq!(asked.load(std::sync::atomic::Ordering::Relaxed), 1);
    }

    #[test]
    fn a_plugin_for_one_page() {
        struct Copies;
        impl SimpleRecipePlugin<Words> for Copies {
            fn is_handled_input(&self, _: &Context, input: &TypedIngredient) -> bool {
                crate::testing::read(input) == "input"
            }
            fn is_handled_output(&self, _: &Context, _: &TypedIngredient) -> bool {
                false
            }
            fn recipes_for_input(&self, _: &Context, _: &TypedIngredient) -> Vec<Words> {
                vec![vec![(Input, "input")]]
            }
            fn recipes_for_output(&self, _: &Context, _: &TypedIngredient) -> Vec<Words> {
                vec![]
            }
            fn all_recipes(&self, _: &Context) -> Vec<Words> {
                vec![vec![(Input, "example")]]
            }
        }
        let jei = with(&["page"], &[("page", "table")]);
        jei.recipes().add_plugin(Arc::new(OnePage { page: page("page"), plugin: Copies }));
        assert_eq!(found(&jei, Input, "input"), [vec![(Input, "input")]]);
        assert_eq!(found(&jei, CraftingStation, "table"), [vec![(Input, "example")]]);
        assert!(found(&jei, Output, "input").is_empty());
        assert_eq!(pages(&jei, &[], &[Input], false), ["page"]);
        assert!(pages(&jei, &[], &[Output], false).is_empty());
    }
}
