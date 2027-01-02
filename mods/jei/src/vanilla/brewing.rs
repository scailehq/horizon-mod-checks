//! The brewing stand's page: `BrewingRecipeCategory`, `BrewingRecipeMakerCommon` and
//! `BrewingRecipeUtil`.
use super::{displays, stacks};
use crate::api::*;
use crate::gui::colors::{self, GuiColor};
use crate::ingredients::{component, item, subtypes};
use crate::log;
use mod_api::{ClientHost, DrawContext, Identifier, ItemStack, PotionIngredient, RecipeRule, Text};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

/// `BrewingRecipeUtil`: which potion is made of which, to count the brews from a bottle of water.
#[derive(Default)]
pub struct Brews(Mutex<HashMap<Uid, Vec<Uid>>>);

fn uid(cx: &Context, stack: &ItemStack) -> Uid {
    cx.jei.ingredients().uid(cx.host, &stack.clone().into(), UidContext::Recipe)
}

impl Brews {
    pub fn add(&self, cx: &Context, inputs: &[ItemStack], output: &ItemStack) {
        let inputs: Vec<Uid> = inputs.iter().map(|input| uid(cx, input)).collect();
        let mut from = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let known = from.entry(uid(cx, output)).or_default();
        for input in inputs {
            if !known.contains(&input) {
                known.push(input);
            }
        }
    }
    /// How many brews it takes, when it can be made at all.
    pub fn steps(&self, cx: &Context, output: &ItemStack) -> Option<u32> {
        let water = uid(cx, &water(cx.host)?);
        self.count(&water, uid(cx, output))
    }
    fn count(&self, water: &Uid, output: Uid) -> Option<u32> {
        let from = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let (mut now, mut seen) = (vec![output], HashSet::new());
        for steps in 0.. {
            if now.contains(water) {
                return Some(steps);
            }
            now = now.iter().filter_map(|potion| from.get(potion)).flatten().filter(|potion| seen.insert((*potion).clone())).cloned().collect();
            if now.is_empty() {
                return None;
            }
        }
        None
    }
}

fn with_potion(host: &dyn ClientHost, mut stack: ItemStack, potion: &Identifier) -> ItemStack {
    stacks::set(host, &mut stack, "minecraft:potion_contents", crate::ingredients::potion_contents(potion));
    stack
}
fn water(host: &dyn ClientHost) -> Option<ItemStack> {
    Some(with_potion(host, ItemStack::of(item(host, "minecraft:potion")?), &Identifier::parse("minecraft:water").ok()?))
}

pub struct Page {
    icon: Option<Picture>,
    background: Sprite,
    blaze_heat: Sprite,
    bubbles: Animated,
    arrow: Animated,
}

/// `BrewingBubblesTickTimer`: bubbles rise in steps, as in the brewing stand.
struct Bubbles(Timer);
const BUBBLES: [i32; 7] = [29, 23, 18, 13, 9, 5, 0];
impl TickTimer for Bubbles {
    fn value(&self) -> i32 {
        BUBBLES[usize::try_from(self.0.value()).unwrap_or(0).min(BUBBLES.len() - 1)]
    }
    fn max(&self) -> i32 {
        BUBBLES[0]
    }
}

impl Page {
    pub fn new(host: &dyn ClientHost) -> Self {
        Self {
            icon: super::icon(host, "brewing_stand"),
            background: Sprite::new("jei:brewing_stand_background_v2", 64, 60),
            blaze_heat: Sprite::new("jei:brewing_stand_blaze_heat", 18, 4),
            bubbles: Animated::with_timer(Sprite::new("jei:brewing_stand_bubbles", 11, 28), Arc::new(Bubbles(Timer::new(14, BUBBLES.len() as i32 - 1, false))), StartDirection::Bottom),
            arrow: Animated::new(Sprite::new("jei:brewing_stand_arrow", 7, 27), 400, StartDirection::Top, false),
        }
    }
}

impl RecipeCategory for Page {
    type Recipe = Brewing;
    fn recipe_type(&self) -> RecipeType<Brewing> {
        recipe_types::brewing()
    }
    fn title(&self) -> Text {
        super::words("gui.jei.category.brewing")
    }
    fn width(&self) -> i32 {
        114
    }
    fn height(&self) -> i32 {
        61
    }
    fn icon(&self) -> Option<Picture> {
        self.icon.clone()
    }
    fn set_recipe(&self, _: &Context, builder: &mut LayoutBuilder, brewing: &Brewing, _: &FocusGroup) {
        for (x, y) in [(1, 37), (24, 44), (47, 37)] {
            builder.input(x, y).add_all(brewing.inputs.iter().cloned());
        }
        builder.input(24, 3).add_all(brewing.ingredients.iter().cloned());
        builder.output(81, 3).add(brewing.output.clone()).standard_background();
    }
    fn create_extras(&self, cx: &Context, extras: &mut Extras, brewing: &Brewing, _: &FocusGroup) {
        let steps = cx.jei.brews().steps(cx, &brewing.output).map_or_else(|| "?".into(), |steps| steps.to_string());
        let words = Text::translate("gui.jei.category.brewing.steps", vec![Text::literal(steps)]);
        extras.text(vec![words], 42, 12).color(colors::get(GuiColor::BrewingSteps)).position(70, 28);
    }
    fn draw(&self, cx: &Context, draw: &mut dyn DrawContext, _: &Brewing, _: &[RecipeSlot], _: [f64; 2]) {
        for (picture, x, y) in [(&self.background as &dyn Drawable, 0.0, 1.0), (&self.blaze_heat, 5.0, 30.0), (&self.bubbles, 9.0, 1.0), (&self.arrow, 43.0, 3.0)] {
            picture.draw(cx, draw, x, y, RenderContext::Icon);
        }
    }
    fn identifier(&self, brewing: &Brewing) -> Option<Identifier> {
        Some(brewing.uid.clone())
    }
}

/// `PotionSubtypeInterpreter.getStringName`.
fn name(host: &dyn ClientHost, stack: &ItemStack) -> String {
    if stack.components().is_none_or(|patch| patch.as_nbt().is_empty()) {
        return String::new();
    }
    format!("{}.effect_id.{}", stacks::description_id(host, stack.item()), subtypes::potion(host, stack).unwrap_or_else(|| "none".into()))
}

/// What fits an ingredient: its items, with each potion that may be in them. Without a word about the
/// potion, that is the empty bottle and every potion there is.
fn bottles(host: &dyn ClientHost, wanted: &PotionIngredient, is_input: bool) -> Vec<ItemStack> {
    let items = wanted.ingredient.order.iter().filter_map(|id| item(host, id)).map(ItemStack::of);
    match &wanted.potions {
        Some(potions) => {
            let potions: Vec<_> = potions.iter().filter_map(|potion| Identifier::parse(potion).ok()).collect();
            items.flat_map(|stack| potions.iter().map(|potion| with_potion(host, stack.clone(), potion)).collect::<Vec<_>>()).collect()
        }
        None if is_input => {
            let potions = host.registry_entries("minecraft:potion").unwrap_or_default();
            items
                .flat_map(|stack| {
                    let with: Vec<_> = if holds_potion(host, &stack) { potions.iter().map(|potion| with_potion(host, stack.clone(), potion)).collect() } else { Vec::new() };
                    std::iter::once(stack).chain(with)
                })
                .collect()
        }
        None => items.collect(),
    }
}
/// `PotionItem`: a bottle that potions come in.
fn holds_potion(host: &dyn ClientHost, stack: &ItemStack) -> bool {
    host.item_default_component(stack.item(), "minecraft:potion_contents").is_some() && stack.item().id(host) != "minecraft:tipped_arrow"
}

/// Every potion that can be brewed, those with the fewest brews first.
pub fn recipes(cx: &Context) -> Vec<Brewing> {
    let host = cx.host;
    let mut out: Vec<Brewing> = Vec::new();
    // Minecraft brews with the first recipe that fits.
    let mut taken: HashSet<(Uid, Uid)> = HashSet::new();
    let mut others = Vec::new();
    for recipe in displays::recipes(host, "minecraft:brewing") {
        if cx.jei.extensions().brewing(&recipe).is_some() {
            others.push(recipe);
            continue;
        }
        let Some(RecipeRule::Brewing { input, reagent, result }) = recipe.recipe().and_then(|recipe| recipe.rule.as_ref()) else {
            log::info(format_args!("Can't handle brewing recipe: {}", recipe.id));
            continue;
        };
        let reagents = bottles(host, reagent, false);
        for before in bottles(host, input, true) {
            for reagent in &reagents {
                if taken.insert((uid(cx, &before), uid(cx, reagent))) {
                    add(cx, &mut out, &before, reagent, result);
                }
            }
        }
    }
    for recipe in others {
        let Some(extension) = cx.jei.extensions().brewing(&recipe) else { continue };
        for made in log::guard(|| format!("Failed to handle custom brewing recipe {}", recipe.id), || extension.recipes(cx, &recipe)).unwrap_or_default() {
            if !out.iter().any(|known| known.uid == made.uid) {
                out.push(made);
            }
        }
    }
    out.sort_by_cached_key(|brewing| cx.jei.brews().steps(cx, &brewing.output).unwrap_or(u32::MAX));
    out
}

fn add(cx: &Context, out: &mut Vec<Brewing>, before: &ItemStack, reagent: &ItemStack, result: &ItemStack) {
    let host = cx.host;
    if holds_potion(host, before) && holds_potion(host, result) && component(host, result, "minecraft:potion_contents").is_none_or(|_| subtypes::potion(host, result).is_none()) {
        return;
    }
    if uid(cx, before) == uid(cx, result) {
        return;
    }
    let id = result.item().id(host).to_string();
    let namespace = id.split_once(':').map_or("minecraft", |id| id.0);
    let Some(name) = stacks::made_id(namespace, &format!("{}.to.{}", name(host, before), name(host, result))) else { return };
    if let Some(known) = out.iter_mut().find(|brewing| brewing.uid == name) {
        if !known.ingredients.iter().any(|other| uid(cx, other) == uid(cx, reagent)) {
            known.ingredients.push(reagent.clone());
        }
        return;
    }
    out.push(Brewing::new(cx, vec![reagent.clone()], vec![before.clone()], result.clone(), name));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn brews_are_counted_from_water() {
        let uid = |name: &str| Uid::Other(name.into());
        let brews = Brews::default();
        for (to, from) in [("awkward", &["water"] as &[&str]), ("speed", &["awkward", "long_speed"]), ("long_speed", &["speed"]), ("luck", &["nothing"])] {
            brews.0.lock().unwrap().insert(uid(to), from.iter().map(|name| uid(name)).collect());
        }
        let steps = ["water", "awkward", "speed", "long_speed", "luck"].map(|name| brews.count(&uid("water"), uid(name)));
        assert_eq!(steps, [Some(0), Some(1), Some(2), Some(3), None]);
    }
}
