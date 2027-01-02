//! What every mod said about screens: `IScreenHelper`, and JEI's registration of gui handlers.
use crate::api::*;
use crate::log;
use mod_api::{Identifier, ItemStack};
use std::sync::Arc;

/// Every handler of screens: `IGuiHandlerRegistration` while JEI starts, `IScreenHelper` afterwards.
#[derive(Default)]
pub struct ScreenHandlers {
    containers: Vec<(Screens, Arc<dyn ContainerHandler>)>,
    global: Vec<Arc<dyn GlobalHandler>>,
    screens: Vec<(Screens, Arc<dyn ScreenHandler>)>,
    ghosts: Vec<(Screens, Arc<dyn GhostHandler>)>,
}

struct ClickAreas(Rect, Vec<Identifier>);
impl ContainerHandler for ClickAreas {
    fn click_areas(&self, _: &Context, _: &Screen, _: [f64; 2]) -> Vec<ClickArea> {
        vec![ClickArea::recipes(self.0, self.1.clone())]
    }
}


impl ScreenHandlers {
    /// `addGuiContainerHandler`.
    pub fn add_container(&mut self, screens: Screens, handler: impl ContainerHandler + 'static) {
        // Those for the same screens stay together, as in Java.
        let at = self.containers.iter().rposition(|entry| entry.0 == screens).map_or(self.containers.len(), |at| at + 1);
        self.containers.insert(at, (screens, Arc::new(handler)));
    }
    /// `addRecipeClickArea`: a click there shows these pages.
    pub fn add_recipe_click_area(&mut self, screens: Screens, area: Rect, pages: Vec<Identifier>) {
        self.add_container(screens, ClickAreas(area, pages));
    }
    /// `addGlobalGuiHandler`.
    pub fn add_global(&mut self, handler: impl GlobalHandler + 'static) {
        self.global.push(Arc::new(handler));
    }
    /// `addGuiScreenHandler`. The last one for the same screens counts.
    pub fn add_screen(&mut self, screens: Screens, handler: impl ScreenHandler + 'static) {
        self.screens.retain(|entry| entry.0 != screens);
        // The one for all windows is the last to be asked.
        let at = if screens == Screens::Containers { self.screens.len() } else { 0 };
        self.screens.insert(at, (screens, Arc::new(handler)));
    }
    /// `addGhostIngredientHandler`. Not for the inventories, where it would be in JEI's way.
    pub fn add_ghost(&mut self, screens: Screens, handler: impl GhostHandler + 'static) {
        if matches!(screens, Screens::Inventory | Screens::Creative) {
            log::error(format_args!("you cannot add a ghost ingredient handler for {screens:?}, it would interfere with using JEI"));
            return;
        }
        self.ghosts.push((screens, Arc::new(handler)));
    }

    fn containers<'a>(&'a self, screen: &'a Screen) -> impl Iterator<Item = &'a Arc<dyn ContainerHandler>> {
        self.containers.iter().filter(|entry| screen.is_container() && entry.0.matches(screen)).map(|entry| &entry.1)
    }
    fn screens<'a>(&'a self, screen: &'a Screen) -> impl Iterator<Item = &'a Arc<dyn ScreenHandler>> {
        self.screens.iter().filter(|entry| entry.0.matches(screen)).map(|entry| &entry.1)
    }

    /// `getGuiProperties`: where JEI's lists go around. None: no lists on this screen.
    pub fn properties(&self, cx: &Context, screen: &Screen) -> Option<GuiProperties> {
        self.screens(screen).find_map(|handler| ask(|| handler.properties(cx, screen)).flatten())
    }
    /// `getGuiExclusionAreas`.
    pub fn exclusion_areas(&self, cx: &Context, screen: &Screen) -> Vec<Rect> {
        let mut areas: Vec<_> = self.global.iter().filter_map(|handler| ask(|| handler.extra_areas(cx))).flatten().collect();
        areas.extend(self.containers(screen).filter_map(|handler| ask(|| handler.extra_areas(cx, screen))).flatten());
        areas
    }
    /// `getClickableIngredientUnderMouse`: the first one counts.
    pub fn ingredients_under_mouse(&self, cx: &Context, screen: &Screen, mouse: [f64; 2]) -> Vec<Clickable> {
        let mut found: Vec<Clickable> = self.containers(screen).filter_map(|handler| ask(|| handler.clickable_ingredient(cx, screen, mouse)).flatten()).collect();
        found.extend(self.screens(screen).filter_map(|handler| ask(|| handler.clickable_ingredient(cx, screen, mouse)).flatten()));
        found.extend(self.global.iter().filter_map(|handler| ask(|| handler.clickable_ingredient(cx, mouse)).flatten()));
        found.retain(|clickable| cx.jei.ingredients().checked(cx.host, clickable.ingredient.clone()).is_some());
        found.extend(hovered_slot(cx, screen, mouse));
        found
    }
    /// `getGuiClickableArea`: those below the mouse. `mouse` counts from the window's corner.
    pub fn click_areas(&self, cx: &Context, screen: &Screen, mouse: [f64; 2]) -> Vec<ClickArea> {
        let mouse = [mouse[0] - f64::from(screen.area.x), mouse[1] - f64::from(screen.area.y)];
        self.containers(screen).filter_map(|handler| ask(|| handler.click_areas(cx, screen, mouse))).flatten().filter(|area| area.area.contains(mouse[0], mouse[1])).collect()
    }
    /// `getGhostIngredientHandlers`. As in the original one for exactly this screen comes twice: once by the screen's own
    /// class and once by all classes it is one of. So its places are coloured twice, which makes them a stronger green.
    pub fn ghosts(&self, screen: &Screen) -> Vec<Arc<dyn GhostHandler>> {
        let exact = self.ghosts.iter().filter(|entry| entry.0 != Screens::Containers && entry.0.matches(screen));
        exact.chain(self.ghosts.iter().filter(|entry| entry.0.matches(screen))).map(|entry| entry.1.clone()).collect()
    }
}

fn ask<T>(run: impl FnOnce() -> T) -> Option<T> {
    log::guard(|| "A mod's screen handler crashed".into(), run)
}

fn hovered_slot(cx: &Context, screen: &Screen, mouse: [f64; 2]) -> Option<Clickable> {
    let menu = screen.handle?;
    if screen.id == "creative" {
        // Its items for taking aren't slots of the window, so the slot is found by its place.
        let ingredient = cx.jei.ingredients().checked(cx.host, cx.host.screen_hovered_stack()?)?;
        let taking = menu.creative_catalog(cx.host).unwrap_or_default().into_iter().map(|(area, _)| area);
        let own = menu.slot_boxes(cx.host).unwrap_or_default().into_iter().flatten();
        let areas = taking.chain(own).map(|[x, y, ..]| Rect::new(x as i32, y as i32, 16, 16));
        let area = areas.into_iter().find(|area| area.contains(mouse[0], mouse[1]))?;
        return Some(Clickable { ingredient, area });
    }
    let at = menu.hovered_slot(cx.host)?;
    let stack: ItemStack = menu.slot(cx.host, at)??;
    let [x, y, ..] = (*menu.slot_boxes(cx.host)?.get(at)?)?;
    let ingredient = cx.jei.ingredients().checked(cx.host, stack)?;
    Some(Clickable { ingredient, area: Rect::new(x as i32, y as i32, 16, 16) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    struct Tank(&'static str, Rect);
    impl ContainerHandler for Tank {
        fn extra_areas(&self, _: &Context, _: &Screen) -> Vec<Rect> {
            vec![self.1]
        }
        fn clickable_ingredient(&self, _: &Context, _: &Screen, mouse: [f64; 2]) -> Option<Clickable> {
            self.1.contains(mouse[0], mouse[1]).then(|| Clickable { ingredient: word(self.0), area: self.1 })
        }
    }
    struct Broken;
    impl ContainerHandler for Broken {
        fn extra_areas(&self, _: &Context, _: &Screen) -> Vec<Rect> {
            panic!("broken")
        }
    }
    struct At(i32);
    impl ScreenHandler for At {
        fn properties(&self, _: &Context, screen: &Screen) -> Option<GuiProperties> {
            (self.0 > 0).then(|| GuiProperties { area: Rect::new(self.0, 0, 10, 10), window: screen.window })
        }
    }

    #[test]
    fn every_screen_gets_its_own_handlers() {
        let jei = jei();
        let cx = Context { host: &Player, jei: &jei };
        let screen = |id: &str, menu: Option<&str>, own: Option<&str>| Screen { id: id.into(), menu: menu.map(Into::into), mod_screen: own.map(Into::into), area: Rect::new(100, 50, 176, 166), window: [400, 300], ..Screen::default() };
        let furnace = screen("inventory", Some("minecraft:furnace"), None);
        let own = screen("inventory", None, Some("some:screen"));
        let pause = screen("paused", None, None);

        let mut handlers = ScreenHandlers::default();
        let page = Identifier::parse("minecraft:smelting").unwrap();
        handlers.add_container(Screens::Menu("minecraft:furnace".into()), Tank("lava", Rect::new(0, 0, 20, 20)));
        handlers.add_container(Screens::Containers, Tank("all", Rect::new(10, 10, 20, 20)));
        handlers.add_container(Screens::Menu("minecraft:furnace".into()), Broken);
        handlers.add_recipe_click_area(Screens::Menu("minecraft:furnace".into()), Rect::new(78, 32, 28, 23), vec![page.clone()]);
        handlers.add_screen(Screens::Containers, At(1));
        handlers.add_screen(Screens::Mod("some:screen".into()), At(2));
        handlers.add_screen(Screens::Menu("minecraft:furnace".into()), At(0));

        let left = |screen: &Screen| handlers.properties(&cx, screen).map(|gui| gui.area.x);
        assert_eq!([left(&furnace), left(&own), left(&pause)], [Some(1), Some(2), None]);
        assert_eq!(handlers.exclusion_areas(&cx, &furnace), [Rect::new(0, 0, 20, 20), Rect::new(10, 10, 20, 20)]);
        assert!(handlers.exclusion_areas(&cx, &pause).is_empty());
        let below = |screen: &Screen| handlers.ingredients_under_mouse(&cx, screen, [15.0, 15.0]).iter().map(|found| read(&found.ingredient)).collect::<Vec<_>>();
        assert_eq!(below(&furnace), ["lava", "all"]);
        assert!(below(&own).is_empty());

        assert!(handlers.click_areas(&cx, &furnace, [177.0, 90.0]).is_empty());
        let areas = handlers.click_areas(&cx, &furnace, [178.0, 90.0]);
        assert_eq!(areas.len(), 1);
        (areas[0].click)(&cx);
        assert!(matches!(&jei.take_actions()[..], [Action::ShowPages(pages)] if pages[0] == page));
    }
}
