//! From what a slot stands for to the ingredients in it: `SlotDisplayIngredientResolver`,
//! `SlotDisplayIngredientExpander`, `DisplayIngredientAcceptor` and `RecipeSlotIngredients`.
use super::{Ingredients, component};
use crate::api::*;
use mod_api::{FluidStack, Identifier, ItemStack, Tag, Text};
use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

/// `SlotDisplayData`: ingredients that belong together, and what is known about them.
#[derive(Debug)]
pub struct SlotData {
    /// All of them.
    pub ingredients: Vec<TypedIngredient>,
    /// What is known.
    pub info: SlotDisplayInfo,
}

/// `SlotIngredient`: an ingredient, and the group it came with.
#[derive(Clone, Debug)]
pub struct SlotIngredient {
    /// The ingredient.
    pub ingredient: TypedIngredient,
    /// Its group.
    pub data: Option<Arc<SlotData>>,
}

impl From<TypedIngredient> for SlotIngredient {
    fn from(ingredient: TypedIngredient) -> Self {
        Self { ingredient, data: None }
    }
}

impl SlotIngredient {
    fn all_subtypes(&self) -> bool {
        self.data.as_ref().is_some_and(|data| data.info.all_subtypes())
    }
    /// Whether both came in the same group.
    pub fn same_group(&self, other: &Self) -> bool {
        match (&self.data, &other.data) {
            (None, None) => true,
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

type Group = (Vec<TypedIngredient>, SlotDisplayInfo);

fn all_items(cx: &Context) -> Vec<ItemStack> {
    cx.host.item_keys().into_iter().map(ItemStack::of).collect()
}

/// `PotionContents.createItemStack` for every potion.
fn with_potions(cx: &Context, stacks: &[ItemStack]) -> Vec<TypedIngredient> {
    let potions = cx.host.registry_entries("minecraft:potion").unwrap_or_default();
    let with = |potion: &Identifier| {
        let contents = potion_contents(potion);
        stacks.iter().map(|stack| {
            let mut stack = stack.clone();
            crate::vanilla::stacks::set(cx.host, &mut stack, "minecraft:potion_contents", contents.clone());
            stack.into()
        }).collect::<Vec<_>>()
    };
    potions.iter().flat_map(with).collect()
}

/// The component of a bottle with only this potion.
pub fn potion_contents(potion: &Identifier) -> Tag {
    Tag::compound([("potion", Tag::String(potion.to_string().as_str().into()))])
}

fn tag_members(cx: &Context, tag: &Identifier) -> Vec<TypedIngredient> {
    let tags = cx.host.tags();
    tags.key(tag).and_then(|key| tags.items(key)).unwrap_or_default().into_iter().map(Into::into).collect()
}

fn wildcard() -> SlotDisplayInfo {
    SlotDisplayInfo { wildcard_for_subtypes: Said::This(true), ..SlotDisplayInfo::default() }
}

fn header(key: &str, name: Option<Text>) -> Said<Text> {
    Said::This(colored_italic(Text::translate(key, name.into_iter().collect()), "gold"))
}

/// The groups of ingredients a display stands for, with what it says about them.
fn groups(cx: &Context, display: &SlotDisplay) -> Vec<Group> {
    let flat = |display: &SlotDisplay| groups(cx, display).into_iter().flat_map(|group| group.0).collect::<Vec<_>>();
    let over = |display: &SlotDisplay, info: &SlotDisplayInfo| groups(cx, display).into_iter().map(|(all, inner)| (all, info.over(&inner))).collect::<Vec<_>>();
    match display {
        SlotDisplay::Empty => Vec::new(),
        SlotDisplay::AnyFuel => {
            let info = SlotDisplayInfo { tooltip_header: header("jei.tooltip.recipe.any_fuel", None), ..wildcard() };
            vec![(cx.jei.ingredients().fuels(cx.host).iter().cloned().map(Into::into).collect(), info)]
        }
        SlotDisplay::Item(item) => vec![(vec![(*item).into()], wildcard())],
        SlotDisplay::Stack(stack) => vec![(vec![stack.clone().into()], SlotDisplayInfo::default())],
        SlotDisplay::Tag(tag) => vec![(tag_members(cx, tag), SlotDisplayInfo { tag: Said::This(TagKey::item(tag.clone())), ..wildcard() })],
        SlotDisplay::FluidTag(tag, amount) => {
            let tags = cx.host.tags();
            let fluids = tags.key(tag).and_then(|key| tags.fluids(key)).unwrap_or_default();
            let info = SlotDisplayInfo { tag: Said::This(TagKey::fluid(tag.clone())), ..SlotDisplayInfo::default() };
            vec![(fluids.into_iter().map(|fluid| FluidStack::new(fluid, *amount).into()).collect(), info)]
        }
        SlotDisplay::Fluid(fluid) => vec![(vec![FluidStack::new(*fluid, 1000).into()], SlotDisplayInfo::default())],
        SlotDisplay::FluidStack(stack) => vec![(vec![stack.clone().into()], SlotDisplayInfo::default())],
        SlotDisplay::Ingredient(ingredient) => vec![(vec![ingredient.clone()], SlotDisplayInfo::default())],
        SlotDisplay::Composite(all) => all.iter().flat_map(|display| groups(cx, display)).collect(),
        SlotDisplay::WithRemainder(input, _) => groups(cx, input),
        SlotDisplay::WithAnyPotion(child) => {
            let children = flat(child);
            let name = children.iter().find_map(TypedIngredient::item).and_then(|stack| cx.host.hover_name_text(&ItemStack::of(stack.item())).ok());
            let stacks: Vec<_> = children.iter().filter_map(TypedIngredient::item).cloned().collect();
            let all = with_potions(cx, &stacks);
            let info = SlotDisplayInfo { tooltip_header: header("jei.tooltip.recipe.any", name), ..SlotDisplayInfo::default() };
            vec![(all, info)]
        }
        SlotDisplay::OnlyWithComponent(child, id) => {
            let all = flat(child).into_iter().filter(|ingredient| ingredient.item().is_some_and(|stack| component(cx.host, stack, id).is_some())).collect();
            vec![(all, SlotDisplayInfo::default())]
        }
        SlotDisplay::AllSubtypes(child) => over(child, &SlotDisplayInfo { matches_all_subtypes: Said::This(true), ..SlotDisplayInfo::default() }),
        SlotDisplay::Computed(compute) => vec![(compute(cx), SlotDisplayInfo::default())],
        SlotDisplay::Described(child, info) => over(child, info),
    }
}

/// `SlotDisplay.resolveForStacks`: every stack in it, before JEI looks at subtypes.
pub fn stacks_of(cx: &Context, display: &SlotDisplay) -> Vec<ItemStack> {
    groups(cx, display).into_iter().flat_map(|group| group.0).filter_map(|ingredient| ingredient.item().cloned()).collect()
}

/// `SlotDisplayInfo.resolveWildcardForSubtypes`.
fn finish(cx: &Context, role: Role, helper: &dyn IngredientHelper, (all, mut info): Group) -> Vec<SlotIngredient> {
    if info.wildcard_for_subtypes.get() == Some(&true) {
        let has_subtypes = role == Role::Input && all.iter().any(|ingredient| helper.has_subtypes(ingredient));
        let matches = info.matches_all_subtypes.get().copied().unwrap_or(has_subtypes);
        info.matches_all_subtypes = Said::This(matches);
        if has_subtypes && matches && !info.tooltip_header.is_said() && info.tag.get().is_none() {
            info.tooltip_header = header("jei.tooltip.recipe.any", Some(Text::literal(helper.display_name(cx.host, &all[0]))));
        }
    }
    let data = Arc::new(SlotData { ingredients: all, info });
    data.ingredients.iter().map(|ingredient| SlotIngredient { ingredient: ingredient.clone(), data: Some(data.clone()) }).collect()
}

/// `resolveSlotDisplay`: the ingredients of a display: first the items, then the fluids, then the
/// other kinds. With `only`, just that kind.
pub fn resolve(cx: &Context, role: Role, display: &SlotDisplay, only: Option<&IngredientType>) -> Vec<SlotIngredient> {
    let groups = groups(cx, display);
    let ingredients = cx.jei.ingredients();
    let mut out = Vec::new();
    for ty in ingredients.types().into_iter().filter(|ty| only.is_none_or(|only| only == ty)) {
        let Some(helper) = ingredients.helper(&ty) else { continue };
        for (all, info) in &groups {
            let all: Vec<_> = all.iter().filter(|ingredient| ingredient.ty() == ty && helper.is_valid(cx.host, ingredient)).cloned().collect();
            if !all.is_empty() {
                out.extend(finish(cx, role, &*helper, (all, info.clone())));
            }
        }
    }
    out
}

/// `SlotDisplayIngredientExpander.streamForDisplay`: every version of those that stand for all of
/// theirs, or only the ones the player looked up.
pub fn expand(cx: &Context, all: &[Option<SlotIngredient>], focuses: &[&TypedIngredient]) -> Vec<Option<SlotIngredient>> {
    let mut done: HashSet<(*const SlotData, IngredientType, Uid, i64)> = HashSet::new();
    let ingredients = cx.jei.ingredients();
    let mut out = Vec::new();
    for slot in all {
        let Some(slot) = slot else {
            out.push(None);
            continue;
        };
        let (Some(data), true, ty) = (&slot.data, slot.all_subtypes(), slot.ingredient.ty()) else {
            out.push(Some(slot.clone()));
            continue;
        };
        let Some(helper) = ingredients.helper(&ty) else { continue };
        let group = helper.grouping_uid(cx.host, &slot.ingredient);
        let mut replacements: Vec<_> = focuses.iter().filter(|focus| focus.ty() == ty && helper.grouping_uid(cx.host, focus) == group).map(|focus| (*focus).clone()).collect();
        if replacements.is_empty() {
            replacements = ingredients.grouped(&ty, &group);
        }
        if replacements.is_empty() {
            out.push(Some(slot.clone()));
            continue;
        }
        let amount = helper.amount(&slot.ingredient);
        if !done.insert((Arc::as_ptr(data), ty, group, amount)) {
            continue;
        }
        out.extend(replacements.into_iter().map(|ingredient| {
            let ingredient = if amount < 0 || helper.amount(&ingredient) == amount { ingredient } else { helper.copy_with_amount(&ingredient, amount) };
            Some(SlotIngredient { ingredient, data: Some(data.clone()) })
        }));
    }
    out
}

/// How many ingredients one slot goes through at most.
pub const MAX_SHOWN: usize = 100;

/// `calculateDisplayIngredients`: what a slot goes through. Hidden ingredients only when all are.
pub fn display_list(cx: &Context, all: &[Option<SlotIngredient>], focuses: &[&TypedIngredient]) -> Vec<Option<SlotIngredient>> {
    let expanded = expand(cx, all, focuses);
    let shown: Vec<_> = expanded.iter().filter(|slot| slot.as_ref().is_none_or(|slot| is_visible(cx, &slot.ingredient))).take(MAX_SHOWN).cloned().collect();
    if shown.is_empty() { expanded.into_iter().take(MAX_SHOWN).collect() } else { shown }
}

fn is_visible(cx: &Context, ingredient: &TypedIngredient) -> bool {
    cx.jei.ingredients().is_visible(cx, ingredient, UidContext::Recipe)
}

/// `getVisibleSlotIngredients`: all that aren't hidden, with every version.
pub fn visible(cx: &Context, all: &[Option<SlotIngredient>]) -> Vec<TypedIngredient> {
    expand(cx, all, &[]).into_iter().flatten().map(|slot| slot.ingredient).filter(|ingredient| is_visible(cx, ingredient)).collect()
}

/// `getDisplayGroupIngredients`: those that came together with `shown`.
pub fn group_of(all: &[Option<SlotIngredient>], shown: &SlotIngredient) -> Vec<Option<SlotIngredient>> {
    match &shown.data {
        Some(data) => data.ingredients.iter().map(|ingredient| Some(SlotIngredient { ingredient: ingredient.clone(), data: Some(data.clone()) })).collect(),
        None => all.iter().filter(|slot| slot.as_ref().is_some_and(|slot| slot.data.is_none())).cloned().collect(),
    }
}

/// The tag a group comes from: the one it says, or one with exactly these in it.
pub fn tag_of(cx: &Context, data: Option<&SlotData>, all: &[TypedIngredient]) -> Option<TagKey> {
    let equal = || {
        let ty = all.first()?.ty();
        if all.iter().any(|ingredient| ingredient.ty() != ty) {
            return None;
        }
        cx.jei.ingredients().helper(&ty)?.tag_equivalent(cx.host, &all.iter().collect::<Vec<_>>())
    };
    match data.map(|data| &data.info.tag) {
        Some(Said::This(tag)) => Some(tag.clone()),
        Some(Said::Nothing) => None,
        Some(Said::Unsaid) | None => equal(),
    }
}

/// `getMatches`: which of these the player looked up.
pub fn matches(cx: &Context, all: &[Option<SlotIngredient>], focuses: &FocusGroup, role: Role) -> BTreeSet<usize> {
    let ingredients = cx.jei.ingredients();
    let mut out = BTreeSet::new();
    for focus in focuses.of(role) {
        let ty = focus.value.ty();
        let Some(helper) = ingredients.helper(&ty) else { continue };
        let same_kind = || all.iter().enumerate().filter_map(|(i, slot)| Some((i, slot.as_ref().filter(|slot| slot.ingredient.ty() == ty)?)));
        let find = |context| {
            let uid = helper.uid(cx.host, &focus.value, context);
            let group = helper.grouping_uid(cx.host, &focus.value);
            same_kind()
                .filter(|(_, slot)| {
                    helper.uid(cx.host, &slot.ingredient, context) == uid || (context == UidContext::Recipe && slot.all_subtypes() && helper.grouping_uid(cx.host, &slot.ingredient) == group)
                })
                .map(|(i, _)| i)
                .collect::<Vec<_>>()
        };
        let mut found = find(UidContext::Ingredient);
        if found.is_empty() {
            found = find(UidContext::Recipe);
        }
        out.extend(found);
    }
    out
}

impl Ingredients {
    /// `ItemStack`s of every item, for a list that is worked out by a filter.
    pub fn every_item(&self, cx: &Context) -> Vec<ItemStack> {
        all_items(cx)
    }
}
