//! Where JEI's lists go around, on the game's own screens: `JeiGuiPlugin`, `ChatScreenHandler`, and
//! the handlers for the recipe book, the effects and the pop-ups.
use crate::api::*;
use mod_api::{ClientHost, ScreenView, Text};
use crate::chat::Link;
use crate::screens::ScreenHandlers;
use crate::{config, link};

/// The recipe book's tabs: how wide, how high, and how far they hang out of the book.
const TAB: [i32; 3] = [35, 27, 30];
/// `InventoryEffectRenderer.COMPACT_WIDTH`.
const EFFECT: i32 = 32;

/// `AbstractContainerScreenHandler`.
struct Containers;
impl ScreenHandler for Containers {
    fn properties(&self, _: &Context, screen: &Screen) -> Option<GuiProperties> {
        let Rect { x, y, w, h } = screen.area;
        // What sticks out at the left or the top isn't seen. In Java the panel gets bigger by it.
        let area = Rect::new(x.max(0), y.max(0), w - x.min(0), h - y.min(0));
        (screen.window[0] > 0 && screen.window[1] > 0 && area.w > 0 && area.h > 0).then_some(GuiProperties { area, window: screen.window })
    }
}

/// `ChatScreenHandler`.
struct Chat;
impl ScreenHandler for Chat {
    fn properties(&self, _: &Context, _: &Screen) -> Option<GuiProperties> {
        None
    }
    fn clickable_ingredient(&self, cx: &Context, _: &Screen, _: [f64; 2]) -> Option<Clickable> {
        let said = link::said()?;
        let shared = said.command.as_deref().and_then(Link::of_command).and_then(|link| link.find(cx));
        let item = || cx.host.item_from_json(said.item.as_deref()?).ok().flatten().map(TypedIngredient::from);
        let [x, y, w, h] = said.area;
        Some(Clickable { ingredient: shared.or_else(item)?, area: Rect::new(x, y, w, h) })
    }
}

/// `RecipeBookGuiHandler` and `InventoryEffectRendererGuiHandler`, and what other mods told Horizon
/// that they draw there.
struct Beside(Features);
impl ContainerHandler for Beside {
    fn extra_areas(&self, cx: &Context, screen: &Screen) -> Vec<Rect> {
        let told = cx.host.screen_exclusion().into_iter().map(|side| {
            let [x, y, w, h] = side.map(|at| at.round() as i32);
            Rect::new(x, y, w, h)
        });
        around(screen, told, link::book_tabs(), self.0.has_effect_areas(), config::get().ingredient_list.compact_effects)
    }
}
/// `told`: what Horizon says is drawn around the window.
fn around(screen: &Screen, told: impl Iterator<Item = Rect>, tabs: i32, effects: bool, compact: bool) -> Vec<Rect> {
    let panel = screen.area;
    let mut all = Vec::new();
    for area in told {
        if screen.id == "creative" && area.x == panel.x && area.w == panel.w {
            // Creative mode's own tabs. JEI never minds them: they are above and below.
        } else if area.x == panel.right() + 2 && area.y == panel.y {
            // Measured as small ones when they may become small, so the lists don't jump.
            if effects {
                all.push(if compact { Rect::new(area.x, area.y, EFFECT.min(area.w), area.h) } else { area });
            }
        } else {
            all.push(area);
            if [area.w, area.h] == [147, 166] {
                let [w, h, out] = TAB;
                all.extend((0..tabs).map(|tab| Rect::new(area.x - out, area.y + 3 + h * tab, w, h)));
            }
        }
    }
    all
}

/// `InventoryEffectRenderer.getEffectAreas`: where the effects would be if they all had their names.
/// Horizon keeps them in the order it got them, Java by how long they last.
pub(crate) fn wide_effects(host: &dyn ClientHost, view: &ScreenView, room: i32) -> Vec<Rect> {
    let Some(effects) = host.local_player().and_then(|player| host.living(player.entity())).and_then(|living| living.effects(host)) else { return Vec::new() };
    let width = |text: Text| crate::text::width(host, &text);
    let words = effects.iter().map(|effect| {
        let id = effect.id.id(host);
        let mut name = Text::translate(format!("effect.{}", id.replace(':', ".")), vec![]);
        if (1..=9).contains(&effect.amplifier) {
            name = name.append(Text::literal(" ")).append(Text::translate(format!("enchantment.level.{}", effect.amplifier + 1), vec![]));
        }
        width(name).max(width(lasts(effect.duration)))
    });
    let [x, y, w, _] = view.rect.map(|at| at.round() as i32);
    wide(x + w + 2, y, room, &words.collect::<Vec<_>>())
}
/// `MobEffectUtil.formatDuration`.
fn lasts(ticks: i32) -> Text {
    if ticks < 0 {
        return Text::translate("effect.duration.infinite", vec![]);
    }
    let (minutes, seconds) = (ticks / 20 / 60, ticks / 20 % 60);
    let hours = if minutes >= 60 { format!("{:02}:", minutes / 60) } else { String::new() };
    Text::literal(format!("{hours}{:02}:{seconds:02}", minutes % 60))
}
fn wide(x: i32, y: i32, room: i32, words: &[i32]) -> Vec<Rect> {
    let count = words.len() as i32;
    let step = if count > 5 { 132 / (count - 1) } else { 33 };
    let most = if room >= 120 { room - 7 } else { EFFECT };
    words.iter().zip(0..).map(|(words, i)| Rect::new(x, y + i * step, most.min(EFFECT + words + 7), EFFECT)).collect()
}

/// `ToastGuiHandler`.
struct Toasts;
impl GlobalHandler for Toasts {
    fn extra_areas(&self, cx: &Context) -> Vec<Rect> {
        let [w, h] = link::toasts().map(|side| side as i32);
        if !config::get().ingredient_list.toast_reflow || w == 0 || h == 0 {
            return vec![];
        }
        let scale = cx.host.gui_scale().unwrap_or(1).max(1);
        let window = cx.host.window_size().unwrap_or_default()[0].div_ceil(scale) as i32;
        vec![Rect::new(window - w, 0, w, h)]
    }
}

/// What `VanillaPlugin` and `JeiGuiPlugin` register.
pub fn register(screens: &mut ScreenHandlers, features: &Features) {
    screens.add_container(Screens::Containers, Beside(features.clone()));
    screens.add_global(Toasts);
    if features.is_gui_enabled() {
        screens.add_screen(Screens::Containers, Containers);
        screens.add_screen(Screens::Id("chat".into()), Chat);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    fn screen(id: &str, area: Rect) -> Screen {
        Screen { id: id.into(), area, window: [427, 240], ..Screen::default() }
    }
    #[test]
    fn a_window_that_sticks_out() {
        let jei = jei();
        let cx = &Context { host: &Player, jei: &jei };
        let area = |area| Containers.properties(cx, &screen("inventory", area)).map(|gui| gui.area);
        assert_eq!(area(Rect::new(125, 37, 176, 166)), Some(Rect::new(125, 37, 176, 166)));
        // `width -= x` with x below 0 makes it wider: so does Java.
        assert_eq!(area(Rect::new(-10, -4, 176, 166)), Some(Rect::new(0, 0, 186, 170)));
        assert_eq!(area(Rect::new(1, 1, 0, 10)), None);
    }
    #[test]
    fn what_lies_beside_the_inventory() {
        let inventory = screen("inventory", Rect::new(202, 37, 176, 166));
        let told = [Rect::new(39, 37, 147, 166), Rect::new(380, 37, 47, 65), Rect::new(0, 0, 20, 20)];
        let tabs = [Rect::new(9, 40, 35, 27), Rect::new(9, 67, 35, 27)];
        assert_eq!(around(&inventory, told.into_iter(), 2, true, true), [told[0], tabs[0], tabs[1], Rect::new(380, 37, 32, 65), told[2]]);
        assert_eq!(around(&inventory, told.into_iter(), 0, true, false), told);
        assert_eq!(around(&inventory, told.into_iter(), 0, false, false), [told[0], told[2]]);
        let creative = screen("creative", Rect::new(116, 52, 195, 136));
        assert_eq!(around(&creative, [Rect::new(116, 20, 195, 32)].into_iter(), 0, true, true), []);
    }
}
