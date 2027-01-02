//! Fireworks, whose recipes depend on what is put in: `FireworkRocketRecipeCategoryExtension`,
//! `FireworkStarRecipeCategoryExtension` and `FireworkStarRecipeManagerPlugin`.
use super::{dyes, stacks};
use crate::api::*;
use crate::ingredients::{component, item_list};
use mod_api::{ClientHost, Identifier, Ingredient, ItemStack, RecipeRule, RecipeTemplate, Tag};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

const EXPLOSION: &str = "minecraft:firework_explosion";
const FIREWORKS: &str = "minecraft:fireworks";
const GRID: usize = 9;

/// `FireworkExplosion`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
struct Explosion {
    /// Empty is the small ball.
    shape: String,
    colors: Vec<i32>,
    fade: Vec<i32>,
    trail: bool,
    twinkle: bool,
}

const SMALL_BALL: &str = "small_ball";

impl Explosion {
    fn new(shape: &str, colors: Vec<i32>, trail: bool, twinkle: bool) -> Self {
        Self { shape: if shape == SMALL_BALL { String::new() } else { shape.into() }, colors, fade: Vec::new(), trail, twinkle }
    }
    fn read(tag: &Tag) -> Self {
        let Tag::Compound(fields) = tag else { return Self::default() };
        let numbers = |key: &str| match fields.get(&key.into()) {
            Some(Tag::IntArray(all)) => all.clone(),
            Some(Tag::List(all)) => all.iter().filter_map(|one| if let Tag::Int(one) = one { Some(*one) } else { None }).collect(),
            _ => Vec::new(),
        };
        let on = |key: &str| matches!(fields.get(&key.into()), Some(Tag::Byte(on)) if *on != 0);
        let shape = if let Some(Tag::String(shape)) = fields.get(&"shape".into()) { shape.to_string_lossy() } else { String::new() };
        Self { fade: numbers("fade_colors"), ..Self::new(&shape, numbers("colors"), on("has_trail"), on("has_twinkle")) }
    }
    /// What a stack has, or the plain one.
    fn of(host: &dyn ClientHost, stack: &ItemStack) -> Self {
        component(host, stack, EXPLOSION).map(|tag| Self::read(&tag)).unwrap_or_default()
    }
    fn shape(&self) -> &str {
        if self.shape.is_empty() { SMALL_BALL } else { &self.shape }
    }
    fn tag(&self) -> Tag {
        item_list::explosion(self.shape(), &self.colors, &self.fade, self.trail, self.twinkle)
    }
    fn with_fade(&self, fade: Vec<i32>) -> Self {
        Self { fade, ..self.clone() }
    }
}

fn explode(host: &dyn ClientHost, stack: &mut ItemStack, explosion: &Explosion) {
    stacks::set(host, stack, EXPLOSION, explosion.tag());
}
fn rule(recipe: &GameRecipe) -> Option<&RecipeRule> {
    recipe.recipe()?.rule.as_ref()
}
fn field(host: &dyn ClientHost, recipe: &GameRecipe, name: &str) -> SlotDisplay {
    recipe.recipe().and_then(|recipe| recipe.json.get(name)).map_or(SlotDisplay::Empty, |json| super::displays::ingredient(host, json))
}

/// `FireworkRocketRecipeCategoryExtension`.
pub struct Rocket;

/// `Fireworks`: how long it flies, and what goes off.
#[derive(Clone, Debug)]
struct Fireworks {
    duration: u8,
    explosions: Vec<Tag>,
}

impl Fireworks {
    fn of(host: &dyn ClientHost, stack: &ItemStack) -> Option<Self> {
        let Tag::Compound(fields) = component(host, stack, FIREWORKS)? else { return None };
        let duration = match fields.get(&"flight_duration".into()) {
            Some(Tag::Byte(duration)) => *duration as u8,
            Some(Tag::Int(duration)) => *duration as u8,
            _ => 0,
        };
        let explosions = if let Some(Tag::List(all)) = fields.get(&"explosions".into()) { all.to_vec() } else { Vec::new() };
        Some(Self { duration, explosions })
    }
    fn fits(&self) -> bool {
        (1..=3).contains(&self.duration) && 1 + usize::from(self.duration) + self.explosions.len() <= GRID
    }
    fn tag(&self) -> Tag {
        let mut fields = mod_api::Compound::new();
        if self.duration != 0 {
            fields.insert("flight_duration".into(), Tag::Byte(self.duration as i8));
        }
        if !self.explosions.is_empty() {
            fields.insert("explosions".into(), Tag::List(self.explosions.clone()));
        }
        Tag::Compound(fields)
    }
}

/// What tells two rockets apart. Java compares what it means, and one thing can be written in more than one way.
pub(crate) fn rocket_kind(host: &dyn ClientHost, stack: &ItemStack) -> Option<Tag> {
    let mut fireworks = Fireworks::of(host, stack)?;
    fireworks.explosions = fireworks.explosions.iter().map(|one| Explosion::read(one).tag()).collect();
    Some(named(FIREWORKS, fireworks.tag()))
}
/// The same for two stars.
pub(crate) fn star_kind(host: &dyn ClientHost, stack: &ItemStack) -> Option<Tag> {
    component(host, stack, EXPLOSION).map(|tag| named(EXPLOSION, Explosion::read(&tag).tag()))
}
fn named(id: &str, value: Tag) -> Tag {
    Tag::Compound([(id.into(), value)].into_iter().collect())
}

impl Rocket {
    fn usual(cx: &Context, result: &RecipeTemplate) -> Fireworks {
        stacks::create(cx.host, result, None).and_then(|stack| Fireworks::of(cx.host, &stack)).unwrap_or(Fireworks { duration: 1, explosions: Vec::new() })
    }
    fn shown(cx: &Context, recipe: &GameRecipe, fireworks: &Fireworks) -> Vec<SlotDisplay> {
        let mut all = vec![field(cx.host, recipe, "shell")];
        all.extend(std::iter::repeat_n(field(cx.host, recipe, "fuel"), fireworks.duration.into()));
        let star = field(cx.host, recipe, "star");
        all.extend(fireworks.explosions.iter().map(|explosion| {
            let (star, explosion) = (star.clone(), explosion.clone());
            SlotDisplay::Computed(Arc::new(move |cx| {
                let with = |mut stack: ItemStack| {
                    stacks::set(cx.host, &mut stack, EXPLOSION, explosion.clone());
                    stack.into()
                };
                crate::ingredients::stacks_of(cx, &star).into_iter().map(with).collect()
            }))
        }));
        all
    }
}

impl CraftingExtension for Rocket {
    fn is_handled(&self, _: &Context, recipe: &GameRecipe) -> bool {
        matches!(rule(recipe), Some(RecipeRule::FireworkRocket { .. }))
    }
    fn ingredients(&self, cx: &Context, recipe: &GameRecipe) -> Vec<SlotDisplay> {
        let Some(RecipeRule::FireworkRocket { result, .. }) = rule(recipe) else { return Vec::new() };
        Self::shown(cx, recipe, &Self::usual(cx, result))
    }
    fn set_recipe(&self, cx: &Context, builder: &mut LayoutBuilder, recipe: &GameRecipe, focuses: &FocusGroup) {
        let Some(RecipeRule::FireworkRocket { star, result, .. }) = rule(recipe) else { return };
        let Some(plain) = stacks::create(cx.host, result, None) else { return };
        let of_star = |stack: &ItemStack| {
            let explosion = star.test(cx.host, stack).then(|| component(cx.host, stack, EXPLOSION)).flatten()?;
            Some(Fireworks { explosions: vec![explosion], ..Self::usual(cx, result) })
        };
        let fireworks = focuses
            .items(Role::Output)
            .filter(|stack| stack.same_item(&plain))
            .filter_map(|stack| Fireworks::of(cx.host, stack))
            .find(Fireworks::fits)
            .or_else(|| focuses.items(Role::Input).find_map(of_star))
            .unwrap_or_else(|| Self::usual(cx, result));
        let mut output = plain.clone();
        stacks::set(cx.host, &mut output, FIREWORKS, fireworks.tag());
        crafting_grid::output(builder, output);
        crafting_grid::inputs(builder, &Self::shown(cx, recipe, &fireworks), 0, 0);
        builder.invisible(Role::Output).add(SlotDisplay::AllSubtypes(Box::new(SlotDisplay::Stack(plain))));
        builder.invisible(Role::Input).add(SlotDisplay::AllSubtypes(Box::new(field(cx.host, recipe, "star"))));
    }
}

/// How a firework star is made, for one example.
#[derive(Clone, Debug)]
struct Star {
    inputs: Vec<Vec<ItemStack>>,
    output: ItemStack,
    explosion: Explosion,
}

/// `SampleLayout`: examples with the same one share a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Sample {
    colors: usize,
    shaped: bool,
    trail: bool,
    twinkle: bool,
}

impl Sample {
    fn of(recipe: &GameRecipe, star: &Star) -> Self {
        let explosion = &star.explosion;
        if matches!(rule(recipe), Some(RecipeRule::FireworkStarFade { .. })) {
            return Self { colors: explosion.fade.len(), shaped: false, trail: false, twinkle: false };
        }
        Self { colors: explosion.colors.len(), shaped: !explosion.shape.is_empty(), trail: explosion.trail, twinkle: explosion.twinkle }
    }
    fn id(self) -> String {
        format!("{}_{}_{}_{}", self.colors, self.shaped, self.trail, self.twinkle)
    }
}

/// `FireworkStarRecipeCategoryExtension`: both the recipe for a star and the one for its second colour.
#[derive(Default)]
pub struct Stars {
    /// What an ingredient takes, by the names in it.
    accepted: Mutex<HashMap<Vec<String>, Vec<ItemStack>>>,
    samples: Mutex<HashMap<Identifier, (Sample, Identifier)>>,
}

fn copy_of_one(stack: &ItemStack) -> ItemStack {
    let mut one = stack.clone();
    _ = one.set_count(1);
    one
}

impl Stars {
    fn sample(&self, recipe: &GameRecipe) -> Option<(Sample, Identifier)> {
        self.samples.lock().unwrap_or_else(PoisonError::into_inner).get(&recipe.id).cloned()
    }
    /// `getStacks`: what fits, or only what was looked up when that fits.
    fn stacks(&self, cx: &Context, ingredient: &Ingredient, focus: Option<&ItemStack>) -> Vec<ItemStack> {
        if let Some(focus) = focus.filter(|focus| ingredient.test(cx.host, focus)) {
            return vec![copy_of_one(focus)];
        }
        let mut accepted = self.accepted.lock().unwrap_or_else(PoisonError::into_inner);
        let all = accepted
            .entry(ingredient.order.clone())
            .or_insert_with(|| cx.host.item_keys().into_iter().filter(|item| ingredient.items.contains(&item.id(cx.host))).map(ItemStack::of).collect());
        all.clone()
    }
    fn dyes(&self, cx: &Context, ingredient: &Ingredient, focus: Option<&ItemStack>) -> Vec<ItemStack> {
        let is_dye = |stack: &ItemStack| component(cx.host, stack, "minecraft:dye").is_some();
        let mut dyes = self.stacks(cx, ingredient, None);
        dyes.retain(is_dye);
        if let Some(focus) = focus.filter(|focus| ingredient.test(cx.host, focus) && is_dye(focus)) {
            dyes.retain(|dye| !dye.is_stackable_with(focus));
            dyes.insert(0, copy_of_one(focus));
        }
        dyes
    }
    /// `getRecipe`: how to make what was looked up.
    fn recipe(&self, cx: &Context, recipe: &GameRecipe, focuses: &FocusGroup) -> Option<Star> {
        let (output, input) = (focuses.items(Role::Output).next(), focuses.items(Role::Input).next());
        let star = match rule(recipe)? {
            RecipeRule::FireworkStar { .. } => self.create(cx, recipe, output, input),
            RecipeRule::FireworkStarFade { .. } => self.fade(cx, recipe, output, input),
            _ => None,
        };
        star.filter(|star| uses(star, input))
    }
    fn create(&self, cx: &Context, recipe: &GameRecipe, output: Option<&ItemStack>, input: Option<&ItemStack>) -> Option<Star> {
        let Some(RecipeRule::FireworkStar { dye, fuel, trail, twinkle, shapes, result }) = rule(recipe) else { return None };
        let made = stacks::create(cx.host, result, None)?;
        if output.is_some_and(|output| !output.same_item(&made)) {
            return None;
        }
        let dyes = self.dyes(cx, dye, input);
        let first = dyes.first()?;
        let mut explosion = output.map(|output| Explosion::of(cx.host, output)).unwrap_or_default();
        if explosion == Explosion::default() {
            let fits = |ingredient: &Ingredient| input.is_some_and(|input| ingredient.test(cx.host, input));
            let shape = shapes.iter().find(|shape| fits(&shape.ingredient)).map_or(SMALL_BALL, |shape| shape.shape.name());
            explosion = Explosion::new(shape, vec![dyes::firework(cx.host, first)], fits(trail), fits(twinkle));
        }
        if explosion.colors.is_empty() || explosion.colors.len() >= GRID || !explosion.fade.is_empty() {
            return None;
        }
        let mut inputs = vec![self.stacks(cx, fuel, input)];
        inputs.extend(for_colors(cx.host, &dyes, &explosion.colors));
        if !explosion.shape.is_empty() {
            let shape = shapes.iter().find(|shape| shape.shape.name() == explosion.shape)?;
            inputs.push(self.stacks(cx, &shape.ingredient, input));
        }
        for (on, ingredient) in [(explosion.trail, trail), (explosion.twinkle, twinkle)] {
            if on {
                inputs.push(self.stacks(cx, ingredient, input));
            }
        }
        star(cx.host, recipe, inputs, explosion)
    }
    fn fade(&self, cx: &Context, recipe: &GameRecipe, output: Option<&ItemStack>, input: Option<&ItemStack>) -> Option<Star> {
        let Some(RecipeRule::FireworkStarFade { dye, target, result }) = rule(recipe) else { return None };
        let made = stacks::create(cx.host, result, None)?;
        if output.is_some_and(|output| !output.same_item(&made)) {
            return None;
        }
        let dyes = self.dyes(cx, dye, input);
        let first = dyes::firework(cx.host, dyes.first()?);
        let mut before = self.stacks(cx, target, input).first()?.clone();
        let explosion = if let Some(output) = output {
            let explosion = Explosion::of(cx.host, output);
            if explosion.fade.is_empty() || explosion.fade.len() >= GRID {
                return None;
            }
            explode(cx.host, &mut before, &explosion.with_fade(Vec::new()));
            explosion
        } else {
            let mut base = Explosion::of(cx.host, &before);
            if !input.is_some_and(|input| target.test(cx.host, input)) {
                base = Explosion::new(SMALL_BALL, vec![first], false, false);
                explode(cx.host, &mut before, &base);
            }
            base.with_fade(vec![first])
        };
        faded(cx.host, recipe, before, &dyes, explosion)
    }
    /// `createRepresentativeRecipes`: an example of every kind of star.
    fn examples(&self, cx: &Context, recipe: &GameRecipe, focuses: &FocusGroup) -> Vec<Star> {
        let Some(first) = self.recipe(cx, recipe, focuses) else { return Vec::new() };
        let input = focuses.items(Role::Input).next();
        let example = |explosion: &Explosion| match rule(recipe)? {
            RecipeRule::FireworkStar { dye, result, .. } => {
                let dyes = self.dyes(cx, dye, input);
                let colors = sample_colors(cx.host, &explosion.colors, &dyes, input);
                let mut output = stacks::create(cx.host, result, None)?;
                explode(cx.host, &mut output, &Explosion::new(explosion.shape(), colors, explosion.trail, explosion.twinkle));
                self.create(cx, recipe, Some(&output), input)
            }
            RecipeRule::FireworkStarFade { dye, target, .. } => {
                let dyes = self.dyes(cx, dye, input);
                let mut before = first.inputs[0][0].clone();
                if !input.is_some_and(|input| target.test(cx.host, input)) {
                    explode(cx.host, &mut before, &explosion.with_fade(Vec::new()));
                }
                let colors = if explosion.fade.is_empty() { &explosion.colors } else { &explosion.fade };
                let after = Explosion::of(cx.host, &before).with_fade(sample_colors(cx.host, colors, &dyes, input));
                faded(cx.host, recipe, before, &dyes, after)
            }
            _ => None,
        };
        let mut all = vec![first.clone()];
        for explosion in item_list::explosions() {
            if let Some(star) = example(&Explosion::read(&explosion)).filter(|star| uses(star, input))
                && !all.iter().any(|known| known.explosion == star.explosion)
            {
                all.push(star);
            }
        }
        all
    }
    /// `getRepresentativeRecipes`: those of this page.
    fn examples_here(&self, cx: &Context, recipe: &GameRecipe, focuses: &FocusGroup) -> Vec<Star> {
        let here = self.sample(recipe).map(|sample| sample.0).or_else(|| Some(Sample::of(recipe, &self.recipe(cx, recipe, &FocusGroup::EMPTY)?)));
        let mut all = self.examples(cx, recipe, focuses);
        all.retain(|star| Some(Sample::of(recipe, star)) == here);
        all
    }
    /// `createSampleRecipes`: a page for each kind of star. The first keeps the recipe's own name.
    fn pages(&self, cx: &Context, recipe: &GameRecipe) -> Vec<GameRecipe> {
        let mut layouts: Vec<Sample> = Vec::new();
        for star in self.examples(cx, recipe, &FocusGroup::EMPTY) {
            let layout = Sample::of(recipe, &star);
            if !layouts.contains(&layout) {
                layouts.push(layout);
            }
        }
        let mut pages: Vec<GameRecipe> = Vec::new();
        for layout in layouts {
            let page = if pages.is_empty() {
                recipe.clone()
            } else {
                let path = format!("/{}/jei_samples/{}", recipe.id.path(), layout.id());
                let Ok(id) = Identifier::from_parts(recipe.id.namespace(), &path) else { continue };
                recipe.named(id)
            };
            self.samples.lock().unwrap_or_else(PoisonError::into_inner).insert(page.id.clone(), (layout, recipe.id.clone()));
            pages.push(page);
        }
        pages
    }
}

/// `usesInput`.
fn uses(star: &Star, input: Option<&ItemStack>) -> bool {
    input.is_none_or(|input| star.inputs.iter().flatten().any(|stack| stack.is_stackable_with(input)))
}
fn for_colors(host: &dyn ClientHost, dyes: &[ItemStack], colors: &[i32]) -> Vec<Vec<ItemStack>> {
    colors.iter().map(|color| dyes.iter().filter(|dye| dyes::firework(host, dye) == *color).cloned().collect()).collect()
}
/// `sampleColors`: the colours of an example, as far as there are dyes for them.
fn sample_colors(host: &dyn ClientHost, colors: &[i32], dyes: &[ItemStack], input: Option<&ItemStack>) -> Vec<i32> {
    let Some(first) = dyes.first() else { return Vec::new() };
    let known = |color: i32| dyes.iter().any(|dye| dyes::firework(host, dye) == color);
    let mut colors: Vec<i32> = colors.iter().map(|color| if known(*color) { *color } else { dyes::firework(host, first) }).collect();
    if let Some(dye) = input.and_then(|input| dyes.iter().find(|dye| dye.is_stackable_with(input)))
        && let Some(color) = colors.first_mut()
    {
        *color = dyes::firework(host, dye);
    }
    colors
}
fn faded(host: &dyn ClientHost, recipe: &GameRecipe, before: ItemStack, dyes: &[ItemStack], explosion: Explosion) -> Option<Star> {
    let mut inputs = vec![vec![before]];
    inputs.extend(for_colors(host, dyes, &explosion.fade));
    star(host, recipe, inputs, explosion)
}
/// `assemble`: only an example that really makes what was asked is one.
fn star(host: &dyn ClientHost, recipe: &GameRecipe, inputs: Vec<Vec<ItemStack>>, explosion: Explosion) -> Option<Star> {
    if !(2..=GRID).contains(&inputs.len()) {
        return None;
    }
    let grid = inputs.iter().map(|stacks| stacks.first()).collect::<Option<Vec<_>>>()?;
    let output = craft(host, recipe, grid)?;
    let made = component(host, &output, EXPLOSION).map(|tag| Explosion::read(&tag))?;
    (made == explosion).then_some(Star { inputs, output, explosion })
}
/// What Minecraft makes of these (`FireworkStarRecipe.assemble`, `FireworkStarFadeRecipe.assemble`).
fn craft<'s>(host: &dyn ClientHost, recipe: &GameRecipe, grid: impl IntoIterator<Item = &'s ItemStack>) -> Option<ItemStack> {
    match rule(recipe)? {
        RecipeRule::FireworkStar { dye, trail, twinkle, shapes, result, .. } => {
            let mut explosion = Explosion::default();
            for stack in grid {
                if let Some(shape) = shapes.iter().find(|shape| shape.ingredient.test(host, stack)) {
                    explosion.shape = Explosion::new(shape.shape.name(), Vec::new(), false, false).shape;
                } else if twinkle.test(host, stack) {
                    explosion.twinkle = true;
                } else if trail.test(host, stack) {
                    explosion.trail = true;
                } else if dye.test(host, stack) {
                    explosion.colors.push(dyes::firework(host, stack));
                }
            }
            let mut output = stacks::create(host, result, None)?;
            explode(host, &mut output, &explosion);
            Some(output)
        }
        RecipeRule::FireworkStarFade { dye, target, result } => {
            let (mut colors, mut before) = (Vec::new(), None);
            for stack in grid {
                if dye.test(host, stack) {
                    colors.push(dyes::firework(host, stack));
                } else if target.test(host, stack) {
                    before = Some(stack);
                }
            }
            let mut output = stacks::transmute(host, result, before.filter(|_| !colors.is_empty())?)?;
            let explosion = Explosion::of(host, &output).with_fade(colors);
            explode(host, &mut output, &explosion);
            Some(output)
        }
        _ => None,
    }
}

/// The one extension, for both kinds of recipe and for the lookups.
#[derive(Clone, Default)]
pub struct Shared(pub Arc<Stars>);

impl CraftingExtension for Shared {
    fn is_handled(&self, cx: &Context, recipe: &GameRecipe) -> bool {
        self.0.recipe(cx, recipe, &FocusGroup::EMPTY).is_some()
    }
    fn ingredients(&self, cx: &Context, recipe: &GameRecipe) -> Vec<SlotDisplay> {
        let star = match self.0.sample(recipe) {
            Some(_) => self.0.examples_here(cx, recipe, &FocusGroup::EMPTY).into_iter().next(),
            None => self.0.recipe(cx, recipe, &FocusGroup::EMPTY),
        };
        star.map(|star| shown(&star)).unwrap_or_default()
    }
    fn set_recipe(&self, cx: &Context, builder: &mut LayoutBuilder, recipe: &GameRecipe, focuses: &FocusGroup) {
        if focuses.items(Role::Output).next().is_some() {
            if let Some(star) = self.0.recipe(cx, recipe, focuses) {
                crafting_grid::output(builder, star.output.clone());
                crafting_grid::inputs(builder, &shown(&star), 0, 0);
            }
            return;
        }
        let mut examples = self.0.examples_here(cx, recipe, focuses);
        // Looked up as what a crafting table is for, no star has it in it. JEI leaves the recipe empty then, ours shows it as without
        // a lookup. The pack owner chose that (map, D106).
        let focuses = if examples.is_empty() { &FocusGroup::EMPTY } else { focuses };
        if examples.is_empty() {
            examples = self.0.examples_here(cx, recipe, focuses);
        }
        let Some(first) = examples.first() else { return };
        let (Some(RecipeRule::FireworkStar { dye, .. } | RecipeRule::FireworkStarFade { dye, .. }), input) = (rule(recipe), focuses.items(Role::Input).next()) else { return };
        let dyes = self.0.dyes(cx, dye, input);
        let colors = Sample::of(recipe, first).colors;
        let inputs: Vec<Vec<ItemStack>> = (0..first.inputs.len())
            .map(|slot| {
                if (1..=colors).contains(&slot) {
                    // Every dye in turn, each slot one further.
                    let mut dyes = dyes.clone();
                    let by = (slot - 1) % dyes.len().max(1);
                    dyes.rotate_left(by);
                    return dyes;
                }
                let mut all: Vec<ItemStack> = Vec::new();
                for stack in examples.iter().filter_map(|star| star.inputs.get(slot)).flatten() {
                    if !all.iter().any(|known| known.count() == stack.count() && known.is_stackable_with(stack)) {
                        all.push(stack.clone());
                    }
                }
                all
            })
            .collect();
        crafting_grid::listed_inputs(builder, &inputs, 0, 0);
        crafting_grid::output(builder, first.output.clone());
    }
    fn on_displayed_update(&self, cx: &Context, recipe: &GameRecipe, slots: &mut [RecipeSlot], _: &FocusGroup) {
        let inputs: Vec<_> = slots.iter().filter(|slot| slot.role() == Role::Input).map(|slot| slot.displayed_item(cx)).collect();
        if inputs.len() != GRID {
            return;
        }
        if let Some(output) = craft(cx.host, recipe, inputs.iter().flatten())
            && let Some(slot) = slots.iter_mut().find(|slot| slot.role() == Role::Output)
        {
            slot.show_instead(cx, |slot| {
                slot.add(output);
            });
        }
    }
    fn source_recipe_ids(&self, recipe: &GameRecipe) -> Option<Vec<Identifier>> {
        self.0.sample(recipe).map(|sample| vec![sample.1])
    }
}

fn shown(star: &Star) -> Vec<SlotDisplay> {
    star.inputs.iter().map(|stacks| SlotDisplay::Composite(stacks.iter().cloned().map(SlotDisplay::Stack).collect())).collect()
}

/// `FireworkStarRecipeManagerPlugin`: finds how to make exactly the star that was looked up.
pub struct Lookup {
    stars: Shared,
    recipes: Vec<GameRecipe>,
    samples: Vec<GameRecipe>,
}

impl Lookup {
    pub fn new(cx: &Context, stars: Shared) -> Self {
        let mut recipes = super::displays::recipes(cx.host, "minecraft:crafting");
        recipes.retain(|recipe| matches!(rule(recipe), Some(RecipeRule::FireworkStar { .. } | RecipeRule::FireworkStarFade { .. })) && stars.is_handled(cx, recipe));
        let samples = recipes.iter().flat_map(|recipe| stars.0.pages(cx, recipe)).collect();
        Self { stars, recipes, samples }
    }
}

impl SimpleRecipePlugin<GameRecipe> for Lookup {
    fn is_handled_input(&self, cx: &Context, input: &TypedIngredient) -> bool {
        !self.recipes_for_input(cx, input).is_empty()
    }
    fn is_handled_output(&self, cx: &Context, output: &TypedIngredient) -> bool {
        !self.recipes_for_output(cx, output).is_empty()
    }
    fn recipes_for_input(&self, cx: &Context, input: &TypedIngredient) -> Vec<GameRecipe> {
        if input.item().is_none() {
            return Vec::new();
        }
        let focus = Focus::new(Role::Input, input.clone()).into();
        self.samples.iter().filter(|recipe| !self.stars.0.examples_here(cx, recipe, &focus).is_empty()).cloned().collect()
    }
    fn recipes_for_output(&self, cx: &Context, output: &TypedIngredient) -> Vec<GameRecipe> {
        if output.item().is_none() {
            return Vec::new();
        }
        let focus = Focus::new(Role::Output, output.clone()).into();
        self.recipes.iter().filter(|recipe| self.stars.0.recipe(cx, recipe, &focus).is_some()).cloned().collect()
    }
    fn all_recipes(&self, _: &Context) -> Vec<GameRecipe> {
        self.samples.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A firework with all of its fields is the same as one without the usual ones, or a rocket stands in the list twice.
    #[test]
    fn a_firework_is_the_same_however_it_is_written() {
        let full = |shape: &str| {
            let mut fields = mod_api::Compound::new();
            fields.insert("shape".into(), Tag::String(shape.into()));
            fields.insert("colors".into(), Tag::List(vec![Tag::Int(5)]));
            fields.insert("fade_colors".into(), Tag::List(Vec::new()));
            fields.insert("has_trail".into(), Tag::Byte(0));
            fields.insert("has_twinkle".into(), Tag::Byte(1));
            Tag::Compound(fields)
        };
        let short = item_list::explosion("burst", &[5], &[], false, true);
        assert_eq!(Explosion::read(&full("burst")).tag(), short);
        assert_ne!(Explosion::read(&full("star")).tag(), short);
    }
}
