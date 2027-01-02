//! What a mod tells JEI about screens: `mezz.jei.api.gui.handlers`. Where JEI's lists may not be,
//! what is below the mouse, where a click shows recipes, and where an ingredient can be dropped.
use super::*;
use mod_api::{DrawContext, MenuRef, ScreenView, Text};
use std::sync::Arc;

/// The screen the player looks at.
#[derive(Clone, Debug, Default)]
pub struct Screen {
    /// The game's name for it: `inventory` for everything with slots, `creative`, `paused`…
    pub id: String,
    /// The type of the window the server opened, such as `minecraft:furnace`.
    pub menu: Option<String>,
    /// The name of a mod's own screen.
    pub mod_screen: Option<String>,
    /// Where its panel is, in pixels of the interface.
    pub area: Rect,
    /// The size of the whole window.
    pub window: [i32; 2],
    /// How far the game is into the next tick, from 0 to 1.
    pub partial_tick: f32,
    /// The open window, if it has slots.
    pub handle: Option<MenuRef>,
}

impl Screen {
    /// Looks at the open one.
    pub(crate) fn read(host: &dyn ClientHost, view: &ScreenView) -> Self {
        let [x, y, w, h] = view.rect.map(|side| side.round() as i32);
        let scale = host.gui_scale().unwrap_or(1).max(1);
        let window = host.window_size().unwrap_or_default().map(|side| side.div_ceil(scale) as i32);
        Self {
            id: view.id.into(),
            menu: view.menu.map(Into::into),
            mod_screen: host.mod_screen().map(|id| id.to_string()),
            area: Rect::new(x, y, w, h),
            window,
            partial_tick: view.partial_tick,
            // Horizon leaves creative mode's inventory out of the open windows.
            handle: if view.id == "creative" { host.local_player().and_then(|player| player.container_menu(host)) } else { host.screen_menu() },
        }
    }
    /// `AbstractContainerScreen`: whether it has slots.
    pub fn is_container(&self) -> bool {
        self.id == "creative" || (self.id == "inventory" && self.mod_screen.is_none()) || self.handle.is_some()
    }
}

/// For which screens a handler is: the class in the original.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Screens {
    /// Every screen with slots.
    Containers,
    /// The player's own inventory, not the one of creative mode.
    Inventory,
    /// The inventory of creative mode.
    Creative,
    /// The window of a menu type: `minecraft:furnace`.
    Menu(String),
    /// A mod's own screen, by its name.
    Mod(String),
    /// Another screen of the game, by [`Screen::id`].
    Id(String),
}

impl Screens {
    /// Whether it is one of these.
    pub fn matches(&self, screen: &Screen) -> bool {
        match self {
            Self::Containers => screen.is_container(),
            Self::Inventory => screen.id == "inventory" && screen.menu.is_none() && screen.mod_screen.is_none(),
            Self::Creative => screen.id == "creative",
            Self::Menu(id) => screen.menu.as_ref() == Some(id),
            Self::Mod(id) => screen.mod_screen.as_ref() == Some(id),
            Self::Id(id) => screen.id == *id,
        }
    }
}

/// `IClickableIngredient`: an ingredient somewhere on a screen, and its place.
#[derive(Clone, Debug)]
pub struct Clickable {
    /// What it is.
    pub ingredient: TypedIngredient,
    /// Where, in pixels of the interface.
    pub area: Rect,
}

/// `IGuiProperties`: where JEI's lists go around.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct GuiProperties {
    /// The panel of the screen.
    pub area: Rect,
    /// The size of the whole window.
    pub window: [i32; 2],
}

/// `IGuiClickableArea`: a place in a window where a click shows something.
#[derive(Clone)]
pub struct ClickArea {
    /// Where, from the left top corner of the panel.
    pub area: Rect,
    /// Whether it says something while the mouse is on it.
    pub tooltip_enabled: bool,
    /// What it says. Nothing: "Show Recipes".
    pub tooltip: Vec<Text>,
    /// What a click does.
    pub click: Arc<dyn Fn(&Context) + Send + Sync>,
}

impl ClickArea {
    /// `createBasic`: a click shows these pages.
    pub fn recipes(area: Rect, pages: Vec<Identifier>) -> Self {
        Self { area, tooltip_enabled: true, tooltip: Vec::new(), click: Arc::new(move |cx| cx.jei.show_pages(pages.clone())) }
    }
}

/// `IGuiContainerHandler`: about a window with slots.
#[allow(unused_variables)]
pub trait ContainerHandler: Send + Sync {
    /// What it draws outside its panel, where JEI's lists may not be.
    fn extra_areas(&self, cx: &Context, screen: &Screen) -> Vec<Rect> {
        Vec::new()
    }
    /// An ingredient below the mouse that is in no slot, such as a fluid in a tank.
    fn clickable_ingredient(&self, cx: &Context, screen: &Screen, mouse: [f64; 2]) -> Option<Clickable> {
        None
    }
    /// Places where a click shows recipes. `mouse` counts from the panel's left top corner.
    fn click_areas(&self, cx: &Context, screen: &Screen, mouse: [f64; 2]) -> Vec<ClickArea> {
        Vec::new()
    }
}

/// `IGlobalGuiHandler`: about every screen.
#[allow(unused_variables)]
pub trait GlobalHandler: Send + Sync {
    /// Where JEI's lists may not be.
    fn extra_areas(&self, cx: &Context) -> Vec<Rect> {
        Vec::new()
    }
    /// An ingredient below the mouse.
    fn clickable_ingredient(&self, cx: &Context, mouse: [f64; 2]) -> Option<Clickable> {
        None
    }
}

/// `IScreenHandler`: shows JEI's lists beside a screen without slots.
#[allow(unused_variables)]
pub trait ScreenHandler: Send + Sync {
    /// Where its panel is. None: no lists now.
    fn properties(&self, cx: &Context, screen: &Screen) -> Option<GuiProperties>;
    /// An ingredient below the mouse.
    fn clickable_ingredient(&self, cx: &Context, screen: &Screen, mouse: [f64; 2]) -> Option<Clickable> {
        None
    }
}

/// `IGhostIngredientHandler.Target`: a place where an ingredient can be dropped.
#[derive(Clone)]
pub struct GhostTarget {
    /// Where, in pixels of the interface.
    pub area: Rect,
    /// It was dropped there.
    pub accept: Arc<dyn Fn(&Context, &TypedIngredient) + Send + Sync>,
}

/// `IGhostIngredientHandler`: lets the player drag an ingredient out of JEI's lists onto a screen,
/// such as into a filter. It never moves real items.
#[allow(unused_variables)]
pub trait GhostHandler: Send + Sync {
    /// Where this ingredient can go. `start` is true when the player takes it up, false when the
    /// mouse is only on it.
    fn targets(&self, cx: &Context, screen: &Screen, ingredient: &TypedIngredient, start: bool) -> Vec<GhostTarget>;
    /// The player let go of it.
    fn complete(&self, cx: &Context) {}
    /// Whether JEI colours the targets.
    fn highlight_targets(&self) -> bool {
        true
    }
    /// A click with shift: puts it in the first good place. False when there is none.
    fn quick_move(&self, cx: &Context, screen: &Screen, ingredient: &TypedIngredient) -> bool {
        false
    }
}

/// How a button looks now: `IButtonState`.
#[derive(Clone)]
pub struct ButtonState {
    /// Its picture.
    pub icon: Option<Picture>,
    /// Whether it can be pressed.
    pub active: bool,
    /// Whether it is there.
    pub visible: bool,
    /// Whether it looks pressed.
    pub force_pressed: bool,
}

impl Default for ButtonState {
    fn default() -> Self {
        Self { icon: None, active: true, visible: true, force_pressed: false }
    }
}

/// `IIconButtonController`: a small button with a picture. Each time it gets the recipe
/// it stands beside, as it is on the screen now.
#[allow(unused_variables)]
pub trait ButtonController: Send {
    /// It was pressed. While `simulate` only say whether it would do something.
    fn press(&mut self, cx: &Context, layout: &RecipeLayout, simulate: bool, modifiers: mod_api::ClientModifiers) -> bool;
    /// What it says.
    fn tooltip(&self, cx: &Context, layout: &RecipeLayout, tooltip: &mut TooltipBuilder) {}
    /// How it looks, asked every tick.
    fn update(&mut self, cx: &Context, layout: &RecipeLayout, state: &mut ButtonState) {}
    /// Draws more on it.
    fn draw_extras(&self, cx: &Context, layout: &RecipeLayout, draw: &mut dyn DrawContext, area: Rect, mouse: [f64; 2]) {}
}

/// `IRecipeButtonControllerFactory`: a button next to every recipe. None: not next to this one.
pub type RecipeButtonFactory = Arc<dyn Fn(&Context, &RecipeLayout) -> Option<Box<dyn ButtonController>> + Send + Sync>;
