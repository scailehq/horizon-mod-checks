//! Recipes in JEI, when it is there: `RecipeViewerRegistry` and its plugin for JEI. Without JEI nothing here does anything.
use crate::client::canvas::Canvas;
use crate::model::page::Slot;
use mod_api::{ClientHost, ItemStack};

#[cfg(not(feature = "jei"))]
pub use without::*;
#[cfg(feature = "jei")]
pub use with::*;

#[cfg(not(feature = "jei"))]
mod without {
    use super::*;

    /// `JeiRecipeViewerRecipePreview`. There are none.
    pub enum Preview {}

    pub fn register() {}

    pub fn is_there() -> bool {
        false
    }

    pub fn show(_: &dyn ClientHost, _: &ItemStack, _: bool) -> bool {
        false
    }

    impl Preview {
        pub fn find(_: &dyn ClientHost, _: &Slot) -> Option<Preview> {
            None
        }

        pub fn size(&self) -> [i32; 2] {
            match *self {}
        }

        pub fn tick(&mut self, _: &dyn ClientHost) {
            match *self {}
        }

        pub fn draw(&mut self, _: &mut Canvas<'_>, _: [i32; 2], _: [i32; 2], _: f32) {
            match *self {}
        }

        pub fn item(&mut self, _: &dyn ClientHost, _: [i32; 2], _: f32) -> Option<ItemStack> {
            match *self {}
        }

        pub fn click(&mut self, _: &dyn ClientHost, _: [i32; 2], _: f32, _: bool) -> bool {
            match *self {}
        }

        pub fn tell(&mut self, _: &dyn ClientHost, _: [i32; 2], _: f32, _: [i32; 2]) {
            match *self {}
        }
    }
}

#[cfg(feature = "jei")]
mod with {
    use super::*;
    use crate::item::{BOOK, BOOK_ID};
    use crate::log;
    use jei::api::{
        AnyCategory, AnyRecipe, Context, Focus, FocusGroup, Jei, Plugin, RecipeLayout, Role, Scalable, Subtypes, TypedIngredient,
        register_plugin, running,
    };
    use mod_api::{Identifier, Tag};
    use std::sync::Arc;

    /// A background that isn't drawn: `JeiBlankScalableDrawable`.
    const NOTHING: &str = "modonomicon:nothing";

    struct Ours;

    impl Plugin for Ours {
        fn uid(&self) -> Identifier {
            Identifier::parse("modonomicon:modonomicon").expect("a right name")
        }

        /// Every book is another item.
        fn register_subtypes(&self, host: &dyn ClientHost, subtypes: &mut Subtypes) {
            let Some(book) = Identifier::parse(BOOK).ok().and_then(|book| host.item_key(&book)) else { return };
            subtypes.item(book, Arc::new(|_, stack, _| Some(Tag::String(stack.get(&BOOK_ID).unwrap_or_default().as_str().into()))));
        }
    }

    /// Once, while the mod registers.
    pub fn register() {
        register_plugin(Ours);
    }

    /// `isAnyAvailable`.
    pub fn is_there() -> bool {
        running().is_some()
    }

    fn role(uses: bool) -> Role {
        if uses { Role::Input } else { Role::Output }
    }

    /// `RecipeViewerRegistry.show`: false when there is nothing to show.
    pub fn show(host: &dyn ClientHost, stack: &ItemStack, uses: bool) -> bool {
        let found = running().is_some_and(|jei| {
            let focus = Focus::new(role(uses), stack.clone());
            let cx = Context { host, jei: &jei };
            let found = !jei.recipes().categories(&cx, &[], &focus.clone().into(), false).is_empty();
            if found {
                jei.show(focus);
            }
            found
        });
        if !found {
            let what = if uses { "usages" } else { "recipes" };
            log::warn(&format!("No recipe viewer could show {what} for {}.", stack.item().id(host)));
        }
        found
    }

    /// `recipe.equals(candidate)`.
    fn is_same(category: &dyn AnyCategory, one: &AnyRecipe, other: &AnyRecipe) -> bool {
        Arc::ptr_eq(one, other) || category.equality_id(one).is_some_and(|id| category.equality_id(other) == Some(id))
    }

    /// `createLayoutDrawable`.
    fn layout(cx: &Context, page: &Identifier, recipe: &AnyRecipe, focuses: &FocusGroup, background: bool) -> Option<RecipeLayout> {
        let recipes = cx.jei.recipes();
        if background {
            return recipes.layout(cx, page, recipe, focuses);
        }
        recipes.layout_on(cx, page, recipe, focuses, Scalable::new(NOTHING), 0)
    }

    /// `createPreviewById`: on the page of its own kind, or else on whichever page has it.
    fn by_id(cx: &Context, recipe: &str, kind: &str, background: bool) -> Option<RecipeLayout> {
        let id = Identifier::parse(recipe).ok();
        let recipes = cx.jei.recipes();
        let on = |category: &Arc<dyn AnyCategory>| {
            let page = category.uid();
            let all = recipes.lookup_any(cx, &page, &FocusGroup::EMPTY, true);
            let found = all.iter().find(|recipe| id.is_some() && category.identifier(recipe) == id)?;
            layout(cx, &page, found, &FocusGroup::EMPTY, background)
        };
        let own = Identifier::parse(kind).ok().and_then(|kind| recipes.category(&kind));
        own.and_then(on).or_else(|| recipes.categories(cx, &[], &FocusGroup::EMPTY, true).iter().find_map(on))
    }

    /// `createPreviewByIngredients`: the first recipe that has everything that the page asks for.
    fn by_ingredients(cx: &Context, slot: &Slot) -> Option<RecipeLayout> {
        let asked = &slot.attribute;
        let focuses = |role: Role, all: &[ItemStack]| -> Vec<Focus> {
            all.iter().map(|stack| Focus::new(role, stack.clone())).collect()
        };
        let input = focuses(Role::Input, &asked.input);
        let output = focuses(Role::Output, &asked.output);
        let station = focuses(Role::CraftingStation, &asked.workstation);
        let first = [&output, &input, &station].into_iter().find(|all| !all.is_empty())?;
        let first = FocusGroup(first.clone());
        let all = FocusGroup([input, output, station].concat());
        let recipes = cx.jei.recipes();
        recipes.categories(cx, &[], &first, false).iter().find_map(|category| {
            let page = category.uid();
            let mut there = recipes.lookup_any(cx, &page, &first, false);
            for focus in all.all() {
                if there.is_empty() {
                    return None;
                }
                let fitting = recipes.lookup_any(cx, &page, &focus.clone().into(), false);
                there.retain(|recipe| fitting.iter().any(|other| is_same(&**category, recipe, other)));
            }
            there.iter().find_map(|recipe| layout(cx, &page, recipe, &all, asked.background))
        })
    }

    /// `JeiRecipeViewerRecipePreview`: a recipe as JEI shows it.
    pub struct Preview {
        layout: RecipeLayout,
        jei: Arc<Jei>,
    }

    /// `toLocal`. `Math.round` of a `float`.
    fn local(at: [i32; 2], scale: f32) -> [f64; 2] {
        at.map(|side| (f64::from(side as f32 / scale) + 0.5).floor())
    }

    impl Preview {
        /// `createRecipePreview`.
        pub fn find(host: &dyn ClientHost, slot: &Slot) -> Option<Preview> {
            let jei = running()?;
            let cx = Context { host, jei: &jei };
            let id = slot.recipe.as_deref().zip(slot.kind.as_deref());
            let look = || {
                let layout = id.and_then(|(recipe, kind)| by_id(&cx, recipe, kind, slot.attribute.background));
                layout.or_else(|| by_ingredients(&cx, slot))
            };
            // A page of another mod can crash.
            let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(look)).unwrap_or_else(|_| {
                let recipe = slot.recipe.as_deref().unwrap_or("null");
                log::warn(&format!("Failed to create a JEI recipe preview for {recipe}."));
                None
            });
            let layout = found?;
            Some(Preview { layout, jei })
        }

        /// With the border.
        pub fn size(&self) -> [i32; 2] {
            let area = self.layout.area_with_border();
            [area.w, area.h]
        }

        /// Its border begins where it is drawn.
        fn settle(&mut self) {
            let border = (self.layout.area_with_border().w - self.layout.area().w) / 2;
            self.layout.set_position(border, border);
        }

        pub fn tick(&mut self, host: &dyn ClientHost) {
            self.layout.tick(&Context { host, jei: &self.jei });
        }

        /// `mouse` counts from its corner, here and below.
        pub fn draw(&mut self, canvas: &mut Canvas<'_>, [x, y]: [i32; 2], mouse: [i32; 2], scale: f32) {
            self.settle();
            let cx = Context { host: canvas.host, jei: &self.jei };
            let layout = &mut self.layout;
            canvas.push();
            canvas.shift(x as f32, y as f32);
            canvas.scale(scale);
            canvas.grown(|draw| layout.draw(&cx, draw, local(mouse, scale)));
            canvas.pop();
        }

        /// What lies under the mouse.
        fn under(&mut self, host: &dyn ClientHost, mouse: [i32; 2], scale: f32) -> Option<TypedIngredient> {
            self.settle();
            let cx = Context { host, jei: &self.jei };
            let slot = self.layout.slot_under_mouse(&cx, local(mouse, scale))?.slot;
            self.layout.slots()[slot].displayed(&cx)
        }

        /// `getItemStackUnderMouse`.
        pub fn item(&mut self, host: &dyn ClientHost, mouse: [i32; 2], scale: f32) -> Option<ItemStack> {
            self.under(host, mouse, scale)?.item().cloned()
        }

        /// `handleIngredientClick`.
        pub fn click(&mut self, host: &dyn ClientHost, mouse: [i32; 2], scale: f32, uses: bool) -> bool {
            let Some(under) = self.under(host, mouse, scale) else { return false };
            self.jei.show(Focus::new(role(uses), under));
            true
        }

        /// `renderOverlays`: what JEI says of the place under the mouse. The book itself speaks of items.
        pub fn tell(&mut self, host: &dyn ClientHost, mouse: [i32; 2], scale: f32, pointer: [i32; 2]) {
            if self.item(host, mouse, scale).is_none() {
                let cx = Context { host, jei: &self.jei };
                self.layout.tooltip(&cx, local(mouse, scale)).show(&cx, pointer);
            }
        }
    }
}
