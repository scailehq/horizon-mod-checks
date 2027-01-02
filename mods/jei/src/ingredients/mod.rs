//! Everything JEI can show: `IIngredientManager`.
pub(crate) mod fluids;
pub mod item_list;
pub(crate) mod items;
mod slots;
pub mod subtypes;
mod visibility;

pub use fluids::{FluidRenderer, TilingDirection};
pub use slots::{matches, potion_contents, SlotData, SlotIngredient, display_list, expand, group_of, resolve, stacks_of, tag_of, visible};
pub use visibility::Visibility;

use mod_api::serde_json::Value;
use crate::api::*;
use crate::gui::colors;
use crate::log::guard;
use mod_api::ClientHost;
use mod_api::{DrawContext, Identifier, ItemKey, ItemStack, Tag};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, RwLock};
use subtypes::Subtypes;

/// One kind of ingredient, and all of it.
struct Kind {
    ty: IngredientType,
    helper: Arc<dyn IngredientHelper>,
    renderer: Arc<dyn IngredientRenderer>,
    decorators: Vec<Arc<dyn IngredientDecorator>>,
    plugin: Option<Identifier>,
    index: Index,
    aliases: HashMap<Uid, Vec<String>>,
    base_aliases: HashMap<Uid, Vec<String>>,
}

/// `RegisteredIngredientIndex`: all ingredients of a kind in their order, by uid and by group.
#[derive(Default)]
struct Index {
    next: u64,
    order: HashMap<Uid, u64>,
    all: BTreeMap<u64, TypedIngredient>,
    groups: HashMap<Uid, Vec<Uid>>,
    grouping: HashMap<Uid, Uid>,
}

impl Index {
    /// The same uid again takes the old one's place.
    fn put(&mut self, uid: Uid, group: Uid, ingredient: TypedIngredient) {
        let at = *self.order.entry(uid.clone()).or_insert_with(|| {
            self.next += 1;
            self.next
        });
        self.all.insert(at, ingredient);
        match self.grouping.insert(uid.clone(), group.clone()) {
            Some(old) if old == group => return,
            Some(old) => self.leave_group(&uid, &old),
            None => {}
        }
        self.groups.entry(group).or_default().push(uid);
    }
    fn leave_group(&mut self, uid: &Uid, group: &Uid) {
        if let Some(members) = self.groups.get_mut(group) {
            members.retain(|member| member != uid);
            if members.is_empty() {
                self.groups.remove(group);
            }
        }
    }
    fn remove(&mut self, uid: &Uid) {
        if let Some(at) = self.order.remove(uid) {
            self.all.remove(&at);
        }
        if let Some(group) = self.grouping.remove(uid) {
            self.leave_group(uid, &group);
        }
    }
    fn get(&self, uid: &Uid) -> Option<&TypedIngredient> {
        self.all.get(self.order.get(uid)?)
    }
}

/// What changed in the ingredients while the game runs (`IIngredientListener`).
#[derive(Clone, Debug)]
pub enum IngredientChange {
    /// These came.
    Added(Vec<TypedIngredient>),
    /// These went.
    Removed(Vec<TypedIngredient>),
    /// These look different now, or are called something else.
    Updated(Vec<TypedIngredient>),
    /// These are shown again, or no longer shown.
    Visibility(Vec<TypedIngredient>, bool),
}

/// Listens to what changes in the ingredients.
pub type IngredientListener = Arc<dyn Fn(&Context, &IngredientChange) + Send + Sync>;

/// Every kind of ingredient and everything of each kind.
pub struct Ingredients {
    kinds: RwLock<Vec<Kind>>,
    subtypes: Arc<Subtypes>,
    /// What is hidden.
    pub visibility: Visibility,
    listeners: RwLock<Vec<IngredientListener>>,
    fuels: RwLock<Option<Arc<Vec<ItemStack>>>>,
    crashing_pictures: RwLock<HashSet<(IngredientType, Uid)>>,
    crashing_tooltips: RwLock<HashSet<(IngredientType, Uid)>>,
    crashing_decorators: RwLock<HashSet<usize>>,
}

impl Ingredients {
    /// Without any kind yet.
    pub(crate) fn new(subtypes: Arc<Subtypes>) -> Self {
        Self {
            kinds: RwLock::default(),
            subtypes,
            visibility: Visibility::default(),
            listeners: RwLock::default(),
            fuels: RwLock::default(),
            crashing_pictures: RwLock::default(),
            crashing_tooltips: RwLock::default(),
            crashing_decorators: RwLock::default(),
        }
    }

    /// `IModIngredientRegistration.register`: a kind of ingredient with everything of it. What isn't
    /// valid is left out.
    pub(crate) fn register(&self, host: &dyn ClientHost, all: Vec<TypedIngredient>, helper: Arc<dyn IngredientHelper>, renderer: Arc<dyn IngredientRenderer>, plugin: Option<Identifier>) {
        let ty = helper.ingredient_type();
        let mut index = Index::default();
        for ingredient in all.into_iter().filter(|ingredient| ingredient.ty() == ty && helper.is_valid(host, ingredient)) {
            index.put(helper.uid(host, &ingredient, UidContext::Ingredient), helper.grouping_uid(host, &ingredient), ingredient);
        }
        let mut kinds = self.kinds.write().unwrap();
        if kinds.iter().any(|kind| kind.ty == ty) {
            crate::log::error(format_args!("Ingredient type is already registered: {}", ty.uid()));
            return;
        }
        kinds.push(Kind { ty, helper, renderer, decorators: Vec::new(), plugin, index, aliases: HashMap::new(), base_aliases: HashMap::new() });
    }

    /// Items and fluids.
    pub(crate) fn register_vanilla(&self, host: &dyn ClientHost) {
        let items = items::Items::new(self.subtypes.clone());
        let list = item_list::create(host, &items).into_iter().map(TypedIngredient::Item).collect();
        self.register(host, list, Arc::new(items), Arc::new(items::Renderer), Some(vanilla()));
        let fluids = fluids::Fluids::new(self.subtypes.clone());
        self.register(host, fluids::list(host), Arc::new(fluids), Arc::new(FluidRenderer::list()), Some(vanilla()));
    }

    fn kind<T>(&self, ty: &IngredientType, f: impl FnOnce(&Kind) -> T) -> Option<T> {
        self.kinds.read().unwrap().iter().find(|kind| kind.ty == *ty).map(f)
    }

    /// `getRegisteredIngredientTypes`.
    pub fn types(&self) -> Vec<IngredientType> {
        self.kinds.read().unwrap().iter().map(|kind| kind.ty.clone()).collect()
    }
    /// `getAllTypedIngredients`: everything of a kind, in the order of the list.
    pub fn all(&self, ty: &IngredientType) -> Vec<TypedIngredient> {
        self.kind(ty, |kind| kind.index.all.values().cloned().collect()).unwrap_or_default()
    }
    /// `getIngredientHelper`.
    pub fn helper(&self, ty: &IngredientType) -> Option<Arc<dyn IngredientHelper>> {
        self.kind(ty, |kind| kind.helper.clone())
    }
    /// `getIngredientRenderer`.
    pub fn renderer(&self, ty: &IngredientType) -> Option<Arc<dyn IngredientRenderer>> {
        self.kind(ty, |kind| kind.renderer.clone())
    }
    /// `getRegisteringPluginUid`.
    pub fn plugin(&self, ty: &IngredientType) -> Option<Identifier> {
        self.kind(ty, |kind| kind.plugin.clone()).flatten()
    }
    /// `addIngredientDecorator`.
    pub fn add_decorator(&self, ty: &IngredientType, decorator: impl IngredientDecorator + 'static) {
        if let Some(kind) = self.kinds.write().unwrap().iter_mut().find(|kind| kind.ty == *ty) {
            kind.decorators.push(Arc::new(decorator));
        }
    }

    /// What makes it the same as another.
    pub fn uid(&self, host: &dyn ClientHost, ingredient: &TypedIngredient, context: UidContext) -> Uid {
        self.helper(&ingredient.ty()).map_or_else(|| Uid::Other("".into()), |helper| helper.uid(host, ingredient, context))
    }
    /// What it is without its subtype.
    pub fn grouping_uid(&self, host: &dyn ClientHost, ingredient: &TypedIngredient) -> Uid {
        self.helper(&ingredient.ty()).map_or_else(|| Uid::Other("".into()), |helper| helper.grouping_uid(host, ingredient))
    }
    /// `IStackHelper.isEquivalent`, for any kind.
    pub fn same(&self, host: &dyn ClientHost, a: &TypedIngredient, b: &TypedIngredient, context: UidContext) -> bool {
        a.ty() == b.ty() && self.uid(host, a, context) == self.uid(host, b, context)
    }
    /// Its name.
    pub fn display_name(&self, host: &dyn ClientHost, ingredient: &TypedIngredient) -> String {
        self.helper(&ingredient.ty()).map(|helper| helper.display_name(host, ingredient)).unwrap_or_default()
    }
    /// The one in the list with this uid.
    pub fn by_uid(&self, ty: &IngredientType, uid: &Uid) -> Option<TypedIngredient> {
        self.kind(ty, |kind| kind.index.get(uid).cloned()).flatten()
    }
    /// Every version of it in the list.
    pub(crate) fn grouped(&self, ty: &IngredientType, group: &Uid) -> Vec<TypedIngredient> {
        self.kind(ty, |kind| kind.index.groups.get(group).into_iter().flatten().filter_map(|uid| kind.index.get(uid).cloned()).collect()).unwrap_or_default()
    }
    /// `normalizeTypedIngredient`: one item, a bucket of a fluid.
    pub fn normalize(&self, ingredient: &TypedIngredient) -> TypedIngredient {
        self.helper(&ingredient.ty()).map_or_else(|| ingredient.clone(), |helper| helper.normalize(ingredient))
    }
    /// `createTypedIngredient`: none when it isn't valid.
    pub fn checked(&self, host: &dyn ClientHost, ingredient: impl Into<TypedIngredient>) -> Option<TypedIngredient> {
        let ingredient = ingredient.into();
        self.helper(&ingredient.ty())?.is_valid(host, &ingredient).then_some(ingredient)
    }

    pub(crate) fn add_alias(&self, host: &dyn ClientHost, ingredient: &TypedIngredient, alias: &str) {
        let uid = self.uid(host, ingredient, UidContext::Ingredient);
        if let Some(kind) = self.kinds.write().unwrap().iter_mut().find(|kind| kind.ty == ingredient.ty()) {
            kind.aliases.entry(uid).or_default().push(alias.to_owned());
        }
    }
    pub(crate) fn add_base_alias(&self, ty: &IngredientType, base: Uid, alias: &str) {
        if let Some(kind) = self.kinds.write().unwrap().iter_mut().find(|kind| kind.ty == *ty) {
            kind.base_aliases.entry(base).or_default().push(alias.to_owned());
        }
    }
    /// `registerExtraIngredients`: more of the kinds there are, while JEI starts.
    pub(crate) fn add_extra(&self, host: &dyn ClientHost, extra: Vec<TypedIngredient>) {
        for ingredient in extra {
            let Some(helper) = self.helper(&ingredient.ty()) else { continue };
            if !helper.is_valid(host, &ingredient) {
                crate::log::error(format_args!("Attempted to add an invalid ingredient: {}", helper.error_info(host, &ingredient)));
                continue;
            }
            let (uid, group) = (helper.uid(host, &ingredient, UidContext::Ingredient), helper.grouping_uid(host, &ingredient));
            if let Some(kind) = self.kinds.write().unwrap().iter_mut().find(|kind| kind.ty == ingredient.ty()) {
                kind.index.put(uid, group, ingredient);
            }
        }
    }
    /// `getIngredientAliases`: other names it can be found by, in the player's language.
    pub fn aliases(&self, host: &dyn ClientHost, ingredient: &TypedIngredient) -> Vec<String> {
        let uid = self.uid(host, ingredient, UidContext::Ingredient);
        let mut names = self
            .kind(&ingredient.ty(), |kind| {
                let base = ingredient.base().and_then(|base| kind.base_aliases.get(&base));
                kind.aliases.get(&uid).into_iter().chain(base).flatten().cloned().collect::<Vec<_>>()
            })
            .unwrap_or_default();
        for name in &mut names {
            *name = host.translate(name).unwrap_or_else(|| std::mem::take(name));
        }
        names.sort_by(|a, b| compare_ignore_case(a, b));
        names
    }

    /// `registerIngredientListener`.
    pub fn listen(&self, listener: IngredientListener) {
        self.listeners.write().unwrap().push(listener);
    }
    pub(crate) fn tell(&self, cx: &Context, change: &IngredientChange) {
        let listeners = self.listeners.read().unwrap().clone();
        for listener in listeners {
            listener(cx, change);
        }
    }

    /// `addIngredientsAtRuntime`.
    pub fn add(&self, cx: &Context, ingredients: Vec<TypedIngredient>) {
        for (ty, group) in by_type(ingredients) {
            let Some(helper) = self.helper(&ty) else { continue };
            crate::log::info(format_args!("Ingredients are being added at runtime: {} {}", group.len(), ty.uid()));
            let mut added = Vec::new();
            for ingredient in group {
                if !helper.is_on_server(cx.host, &ingredient) {
                    crate::log::warn(format_args!("Attempted to add an Ingredient that is not on the server: {}", helper.error_info(cx.host, &ingredient)));
                } else if !helper.is_valid(cx.host, &ingredient) {
                    crate::log::warn(format_args!("Attempted to add an invalid ingredient at runtime: {}", helper.error_info(cx.host, &ingredient)));
                } else {
                    let uid = helper.uid(cx.host, &ingredient, UidContext::Ingredient);
                    let group = helper.grouping_uid(cx.host, &ingredient);
                    added.push((uid, group, ingredient));
                }
            }
            if let Some(kind) = self.kinds.write().unwrap().iter_mut().find(|kind| kind.ty == ty) {
                for (uid, group, ingredient) in &added {
                    kind.index.put(uid.clone(), group.clone(), ingredient.clone());
                }
            }
            let shown = added.iter().filter(|(uid, group, ingredient)| self.visibility.set_removed(uid, false) && !self.visibility.is_hidden(cx, ingredient, uid, group, UidContext::Ingredient)).map(|entry| entry.2.clone()).collect::<Vec<_>>();
            self.tell(cx, &IngredientChange::Added(added.into_iter().map(|entry| entry.2).collect()));
            if !shown.is_empty() {
                self.tell(cx, &IngredientChange::Visibility(shown, true));
            }
        }
    }
    /// `removeIngredientsAtRuntime`.
    pub fn remove(&self, cx: &Context, ingredients: Vec<TypedIngredient>) {
        for (ty, group) in by_type(ingredients) {
            let Some(helper) = self.helper(&ty) else { continue };
            crate::log::info(format_args!("Ingredients are being removed at runtime: {} {}", group.len(), ty.uid()));
            let removed: Vec<_> = group
                .into_iter()
                .filter(|ingredient| helper.is_valid(cx.host, ingredient))
                .map(|ingredient| (helper.uid(cx.host, &ingredient, UidContext::Ingredient), helper.grouping_uid(cx.host, &ingredient), ingredient))
                .collect();
            if let Some(kind) = self.kinds.write().unwrap().iter_mut().find(|kind| kind.ty == ty) {
                for (uid, ..) in &removed {
                    kind.index.remove(uid);
                }
            }
            let hidden = removed.iter().filter(|(uid, group, ingredient)| self.visibility.set_removed(uid, true) && !self.visibility.is_hidden(cx, ingredient, uid, group, UidContext::Ingredient)).map(|entry| entry.2.clone()).collect::<Vec<_>>();
            self.tell(cx, &IngredientChange::Removed(removed.into_iter().map(|entry| entry.2).collect()));
            if !hidden.is_empty() {
                self.tell(cx, &IngredientChange::Visibility(hidden, false));
            }
        }
    }
    /// `refreshIngredientsAtRuntime`: their names or tooltips changed.
    pub fn refresh(&self, cx: &Context, ingredients: Vec<TypedIngredient>) {
        for (ty, group) in by_type(ingredients) {
            let mut uids: Vec<Uid> = Vec::new();
            for ingredient in group.iter().filter_map(|ingredient| self.checked(cx.host, ingredient.clone())) {
                let uid = self.uid(cx.host, &ingredient, UidContext::Ingredient);
                if !uids.contains(&uid) {
                    uids.push(uid);
                }
            }
            let updated: Vec<_> = uids.iter().filter_map(|uid| self.by_uid(&ty, uid)).collect();
            if !updated.is_empty() {
                self.tell(cx, &IngredientChange::Updated(updated));
            }
        }
    }
    /// `hideIngredients`: no longer in the list, or no longer in recipes.
    pub fn hide(&self, cx: &Context, ingredients: &[TypedIngredient], contexts: &[UidContext]) {
        self.set_visible(cx, ingredients, contexts, false);
    }
    /// `unhideIngredients`.
    pub fn unhide(&self, cx: &Context, ingredients: &[TypedIngredient], contexts: &[UidContext]) {
        self.set_visible(cx, ingredients, contexts, true);
    }
    fn set_visible(&self, cx: &Context, ingredients: &[TypedIngredient], contexts: &[UidContext], visible: bool) {
        let mut changed = Vec::new();
        for ingredient in ingredients.iter().filter_map(|ingredient| self.checked(cx.host, ingredient.clone())) {
            let mut listed = false;
            for context in contexts {
                let uid = self.uid(cx.host, &ingredient, *context);
                listed |= self.visibility.set_hidden(*context, uid, !visible) && *context == UidContext::Ingredient;
            }
            if listed && !self.visibility.is_removed(&self.uid(cx.host, &ingredient, UidContext::Ingredient), &self.grouping_uid(cx.host, &ingredient)) {
                changed.push(ingredient);
            }
        }
        if !changed.is_empty() {
            self.tell(cx, &IngredientChange::Visibility(changed, visible));
        }
    }
    /// `isIngredientVisible`.
    pub fn is_visible(&self, cx: &Context, ingredient: &TypedIngredient, context: UidContext) -> bool {
        let Some(helper) = self.helper(&ingredient.ty()) else { return false };
        let uid = helper.uid(cx.host, ingredient, UidContext::Ingredient);
        let group = helper.grouping_uid(cx.host, ingredient);
        !self.visibility.is_removed(&uid, &group)
            && !self.visibility.is_hidden(cx, ingredient, &uid, &group, context)
            && !helper.is_hidden_by_tags(cx.host, ingredient)
            && (cx.jei.edit_mode() || !self.visibility.is_hidden_by_player(cx, ingredient, &uid, &group))
    }

    /// Everything that burns, in the order of the registry.
    pub fn fuels(&self, host: &dyn ClientHost) -> Arc<Vec<ItemStack>> {
        if let Some(fuels) = &*self.fuels.read().unwrap() {
            return fuels.clone();
        }
        let fuels: Vec<_> = host.item_keys().into_iter().filter(|item| host.item_burn_time(*item).is_some_and(|time| time > 0)).map(ItemStack::of).collect();
        let fuels = Arc::new(fuels);
        *self.fuels.write().unwrap() = Some(fuels.clone());
        fuels
    }
    /// `ISubtypeManager`.
    pub fn subtypes(&self) -> &Subtypes {
        &self.subtypes
    }

    /// Draws an ingredient, with what other mods draw over it.
    pub fn draw(&self, host: &dyn ClientHost, draw: &mut dyn DrawContext, ingredient: &TypedIngredient, x: f32, y: f32, context: RenderContext) {
        if let Some(renderer) = self.renderer(&ingredient.ty()) {
            self.draw_with(host, draw, &*renderer, ingredient, x, y, context);
        }
    }
    /// The same with another way of drawing it.
    #[expect(clippy::too_many_arguments, reason = "as `draw`, with one more")]
    pub fn draw_with(&self, host: &dyn ClientHost, draw: &mut dyn DrawContext, renderer: &dyn IngredientRenderer, ingredient: &TypedIngredient, x: f32, y: f32, context: RenderContext) {
        let key = |ingredients: &Self| (ingredient.ty(), ingredients.uid(host, ingredient, UidContext::Ingredient));
        let error = |draw: &mut dyn DrawContext| {
            // As in JEI, where drawing starts and not where the ingredient is.
            let color = colors::get(colors::GuiColor::RenderError);
            crate::text::draw(draw, &mod_api::Text::literal("ERR"), [0.0, 0.0], color, false);
            crate::text::draw(draw, &mod_api::Text::literal("OR"), [0.0, 8.0], color, false);
        };
        let crashing = self.crashing_pictures.read().unwrap();
        if !crashing.is_empty() && crashing.contains(&key(self)) {
            return error(draw);
        }
        drop(crashing);
        let paint = |draw: &mut dyn DrawContext| {
            renderer.draw(host, draw, ingredient, x, y, context);
            if context == RenderContext::Ingredient {
                for decorator in self.kind(&ingredient.ty(), |kind| kind.decorators.clone()).unwrap_or_default() {
                    // One that fails is left out from then on; the ingredient itself stays.
                    let id = Arc::as_ptr(&decorator).cast::<()>() as usize;
                    if !self.crashing_decorators.read().unwrap().contains(&id)
                        && guard(|| "Caught an error rendering ingredient decorations".to_owned(), || decorator.draw(host, &mut *draw, ingredient, x, y)).is_none()
                    {
                        self.crashing_decorators.write().unwrap().insert(id);
                    }
                }
            }
        };
        if !crate::config::get().advanced.catch_render_errors {
            return paint(draw);
        }
        if guard(|| format!("Caught an error rendering an Ingredient: {}", self.info(host, ingredient)), || paint(&mut *draw)).is_none() {
            self.crashing_pictures.write().unwrap().insert(key(self));
            error(draw);
        }
    }
    /// `SafeIngredientUtil.getRichTooltip`: the tooltip of an ingredient, and what it is about.
    pub fn tooltip(&self, host: &dyn ClientHost, tooltip: &mut TooltipBuilder, ingredient: &TypedIngredient) {
        if let Some(renderer) = self.renderer(&ingredient.ty()) {
            self.tooltip_with(host, tooltip, &*renderer, ingredient);
        }
    }
    /// The same with another renderer.
    pub fn tooltip_with(&self, host: &dyn ClientHost, tooltip: &mut TooltipBuilder, renderer: &dyn IngredientRenderer, ingredient: &TypedIngredient) {
        let key = (ingredient.ty(), self.uid(host, ingredient, UidContext::Ingredient));
        let red = |key: &str| colored(mod_api::Text::translate(key, Vec::new()), "red");
        if self.crashing_tooltips.read().unwrap().contains(&key) {
            return tooltip.add(red("jei.tooltip.error.crash"));
        }
        tooltip.set_ingredient(ingredient.clone());
        let advanced = host.gui_options().advanced_item_tooltips;
        if guard(|| format!("Caught an error getting an Ingredient's tooltip: {}", self.info(host, ingredient)), || renderer.tooltip(host, &mut *tooltip, ingredient, advanced)).is_none() {
            self.crashing_tooltips.write().unwrap().insert(key);
            tooltip.add(red("jei.tooltip.error.crash"));
        } else if self.crashing_pictures.read().unwrap().contains(&key) {
            tooltip.add(red("jei.tooltip.error.render.crash"));
        }
    }
    /// `SafeIngredientUtil.getPlainTooltipForSearch`: only the words, for searching.
    pub(crate) fn tooltip_for_search(&self, host: &dyn ClientHost, ingredient: &TypedIngredient, advanced: bool) -> Vec<mod_api::Text> {
        let key = (ingredient.ty(), self.uid(host, ingredient, UidContext::Ingredient));
        let Some(renderer) = self.renderer(&key.0) else { return Vec::new() };
        if self.crashing_tooltips.read().unwrap().contains(&key) {
            return Vec::new();
        }
        let mut tooltip = TooltipBuilder { for_search: true, ..TooltipBuilder::new() };
        if guard(|| format!("Caught an error getting an Ingredient's tooltip: {}", self.info(host, ingredient)), || renderer.tooltip(host, &mut tooltip, ingredient, advanced)).is_none() {
            self.crashing_tooltips.write().unwrap().insert(key);
            return Vec::new();
        }
        tooltip.texts().cloned().collect()
    }
    /// `TypedIngredientCodecs`: how an ingredient of any kind is written, `{"type":"item_stack","ingredient":{…}}`.
    pub fn to_json(&self, host: &dyn ClientHost, ingredient: &TypedIngredient) -> Option<mod_api::serde_json::Map<String, Value>> {
        let ty = ingredient.ty();
        let value = self.helper(&ty)?.to_json(host, ingredient)?;
        Some(mod_api::serde_json::Map::from_iter([("type".to_owned(), ty.uid().into()), ("ingredient".to_owned(), value)]))
    }
    /// Reads back what [`to_json`](Self::to_json) wrote. None when it isn't there any more.
    pub fn from_json(&self, host: &dyn ClientHost, value: &Value) -> Option<TypedIngredient> {
        let uid = value.get("type")?.as_str()?;
        let ty = self.types().into_iter().find(|ty| ty.uid() == uid)?;
        self.checked(host, self.helper(&ty)?.from_json(host, value.get("ingredient")?)?)
    }
    /// `ErrorUtil.getIngredientInfo`: a line for the log.
    pub fn info(&self, host: &dyn ClientHost, ingredient: &TypedIngredient) -> String {
        self.helper(&ingredient.ty()).map_or_else(|| format!("{ingredient:?}"), |helper| helper.error_info(host, ingredient))
    }
}

fn by_type(ingredients: Vec<TypedIngredient>) -> Vec<(IngredientType, Vec<TypedIngredient>)> {
    let mut out: Vec<(IngredientType, Vec<TypedIngredient>)> = Vec::new();
    for ingredient in ingredients {
        let ty = ingredient.ty();
        match out.iter_mut().find(|entry| entry.0 == ty) {
            Some(entry) => entry.1.push(ingredient),
            None => out.push((ty, vec![ingredient])),
        }
    }
    out
}

/// Java's `String.compareToIgnoreCase`: per UTF-16 unit, first as a capital and then as a small letter.
pub fn compare_ignore_case(a: &str, b: &str) -> std::cmp::Ordering {
    fn fold(c: u16) -> u16 {
        let Some(c) = char::from_u32(u32::from(c)) else { return c };
        let one = |c: char, mut it: Box<dyn Iterator<Item = char>>| match (it.next(), it.next()) {
            (Some(only), None) => only,
            _ => c,
        };
        let upper = one(c, Box::new(c.to_uppercase()));
        let lower = one(upper, Box::new(upper.to_lowercase()));
        u16::try_from(u32::from(lower)).unwrap_or(c as u16)
    }
    a.encode_utf16().map(fold).cmp(b.encode_utf16().map(fold))
}

/// JEI's own plugin for what Minecraft has.
pub(crate) fn vanilla() -> Identifier {
    Identifier::from_parts("jei", "minecraft").expect("a valid id")
}

/// A component of a stack as it counts: its own, or else the item's.
pub fn component(host: &dyn ClientHost, stack: &ItemStack, id: &str) -> Option<Tag> {
    if let Some(patch) = stack.components() {
        let patch = patch.as_nbt();
        let find = |id: &str| patch.iter().find(|(key, _)| key.to_string_lossy() == id).map(|(_, value)| value.clone());
        if let Some(own) = find(id) {
            return Some(own);
        }
        if find(&format!("!{id}")).is_some() {
            return None;
        }
    }
    host.item_default_component(stack.item(), id)
}

/// The item with this id.
pub fn item(host: &dyn ClientHost, id: &str) -> Option<ItemKey> {
    host.item_key(&Identifier::parse(id).ok()?)
}

/// The name of a tag. None for the ones Horizon made for itself, such as `horizon:class/block`: Java's game has none
/// like them.
pub fn tag_name(host: &dyn ClientHost, tag: mod_api::TagKey) -> Option<Identifier> {
    host.tags().name(tag).filter(|id| id.namespace() != "horizon")
}

/// The tag among `names` that has exactly these in it, in this order.
fn same_tag<K: PartialEq + Copy>(host: &dyn ClientHost, keys: &[K], tags_of: impl Fn(K) -> Option<Vec<mod_api::TagKey>>, members: impl Fn(mod_api::TagKey) -> Option<Vec<K>>) -> Option<Identifier> {
    // A tag with exactly these has the first of them, so only its tags need a look.
    let mut names: Vec<_> = tags_of(*keys.first()?)?.into_iter().filter(|tag| members(*tag).is_some_and(|members| members == keys)).filter_map(|tag| tag_name(host, tag)).collect();
    names.sort_by_key(ToString::to_string);
    names.into_iter().next()
}
