//! JEI's settings: `config/jei/client/jei-client.ini` and the files beside it.
pub mod file;
pub mod sorting;
pub mod value;

use crate::api::{HorizontalAlignment, VerticalAlignment};
use file::{Sheet, sheet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, RwLock};
use value::{Kind, Raw, names, old_list};

/// Where the search box is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchBarPosition {
    /// Under the list.
    Standard,
    /// In the middle of the screen.
    Centered,
}
impl SearchBarPosition {
    /// Whether it is in the middle.
    pub fn is_centered(self) -> bool {
        self == Self::Centered
    }
}
names!(SearchBarPosition { Standard = "STANDARD", Centered = "CENTERED" } else |text| match text.trim_matches('"') {
    on if on.eq_ignore_ascii_case("true") => Some(Self::Centered),
    off if off.eq_ignore_ascii_case("false") => Some(Self::Standard),
    _ => None,
});

/// Where a new bookmark goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BookmarkAddPosition {
    /// Last.
    End,
    /// First.
    Front,
}
names!(BookmarkAddPosition { End = "END", Front = "FRONT" } else |text| match text.trim_matches('"') {
    on if on.eq_ignore_ascii_case("true") => Some(Self::Front),
    off if off.eq_ignore_ascii_case("false") => Some(Self::End),
    _ => None,
});

/// What the list of ingredients is sorted by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IngredientSortStage {
    /// The mod's name.
    ModName,
    /// What kind of ingredient it is.
    IngredientType,
    /// Its name.
    Alphabetical,
    /// Its place in the creative menu.
    CreativeMenu,
    /// Its biggest tag.
    Tag,
    /// Armor, by where it is worn and how strong it is.
    Armor,
    /// How long it lasts.
    MaxDurability,
}
names!(IngredientSortStage {
    ModName = "MOD_NAME",
    IngredientType = "INGREDIENT_TYPE",
    Alphabetical = "ALPHABETICAL",
    CreativeMenu = "CREATIVE_MENU",
    Tag = "TAG",
    Armor = "ARMOR",
    MaxDurability = "MAX_DURABILITY",
});

/// What an older JEI showed at a bookmark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BookmarkTooltipFeature {
    Preview,
    Ingredients,
}
names!(BookmarkTooltipFeature { Preview = "PREVIEW", Ingredients = "INGREDIENTS" });

/// Which recipes come first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RecipeSorterStage {
    /// Those that are bookmarked.
    Bookmarked,
    /// Those that can be made with what the player has.
    Craftable,
}
names!(RecipeSorterStage { Bookmarked = "BOOKMARKED", Craftable = "CRAFTABLE" });

/// How cheat mode gives an item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GiveMode {
    /// Straight into the inventory.
    Inventory,
    /// Held by the mouse.
    MousePickup,
}
names!(GiveMode { Inventory = "INVENTORY", MousePickup = "MOUSE_PICKUP" });

/// Which side the last looked up ingredients are on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryDisplaySide {
    /// With the bookmarks.
    Left,
    /// With the ingredients.
    Right,
}
names!(HistoryDisplaySide { Left = "LEFT", Right = "RIGHT" });

/// When a search looks at something.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SearchMode {
    /// Always.
    Enabled,
    /// Only with its sign in front.
    RequirePrefix,
    /// Never.
    Disabled,
}
names!(SearchMode { Enabled = "ENABLED", RequirePrefix = "REQUIRE_PREFIX", Disabled = "DISABLED" });

/// What is behind a list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackgroundStyle {
    /// Nothing.
    None,
    /// A panel.
    Background,
    /// Its edge.
    BorderOnly,
    /// A box for each ingredient.
    Grid,
}
names!(BackgroundStyle { None = "NONE", Background = "BACKGROUND", BorderOnly = "BORDER_ONLY", Grid = "GRID" } else |text| match text.trim_matches('"') {
    on if on.eq_ignore_ascii_case("true") => Some(Self::Background),
    off if off.eq_ignore_ascii_case("false") => Some(Self::None),
    _ => None,
});

/// Which places a list uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutMode {
    /// A rectangle.
    Rectangular,
    /// Every place that is free.
    MaximizeAvailableSpace,
}
names!(LayoutMode { Rectangular = "RECTANGULAR", MaximizeAvailableSpace = "MAXIMIZE_AVAILABLE_SPACE" });

/// How to go through a list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavigationMode {
    /// Page by page.
    Paged,
    /// With a scroll bar.
    Scrolling,
}
names!(NavigationMode { Paged = "PAGED", Scrolling = "SCROLLING" } else |text| (text.trim_matches('"') == "SMOOTH_SCROLLING").then_some(Self::Scrolling));

/// How to go through the recipes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecipeNavigationMode {
    /// Page by page.
    Paged,
    /// With a scroll bar.
    Scrolling,
}
names!(RecipeNavigationMode { Paged = "PAGED", Scrolling = "SCROLLING" });

/// When the arrows or the scroll bar show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavigationVisibility {
    /// Always.
    Enabled,
    /// When there is more than fits.
    AutoHide,
    /// Never.
    Disabled,
}
names!(NavigationVisibility { Enabled = "ENABLED", AutoHide = "AUTO_HIDE", Disabled = "DISABLED" });

names!(HorizontalAlignment { Left = "LEFT", Center = "CENTER", Right = "RIGHT" });
names!(VerticalAlignment { Top = "TOP", Center = "CENTER", Bottom = "BOTTOM" });

fn had<T: Kind>(raw: &Raw, value: T) -> Option<Raw> {
    Some(old_list::<T>(raw)?.contains(&value).write())
}

sheet! {
    /// `jei-client.ini`.
    Config, client_entries;
    /// Searching.
    search: Search = "search" {
        /// Suggestions while typing.
        completion: bool = false, "searchCompletionEnabled";
        /// How many suggestions.
        completion_rows: i32 = 5, "maxSearchCompletionRows", (1, 100);
        /// Where the box is.
        bar_position: SearchBarPosition = SearchBarPosition::Standard, "centerSearch" => "appearance"."centerSearch";
        /// `@`: by the mod's name.
        mod_name: SearchMode = SearchMode::RequirePrefix, "modNameSearchMode";
        /// `#`: by tag.
        tag: SearchMode = SearchMode::RequirePrefix, "tagSearchMode";
        /// `$`: by what its tooltip says.
        tooltip: SearchMode = SearchMode::Enabled, "tooltipSearchMode";
        /// `^`: by colour.
        color: SearchMode = SearchMode::Disabled, "colorSearchMode";
        /// `&`: by the name the game has for it.
        identifier: SearchMode = SearchMode::Disabled, "identifierSearchMode" => "search"."resourceLocationSearchMode";
        /// `%`: by creative tab.
        creative_tab: SearchMode = SearchMode::Disabled, "creativeTabSearchMode";
        /// Also what only F3 + H shows.
        advanced_tooltips: bool = false, "searchAdvancedTooltips";
        /// `@` also finds a mod by its id.
        mod_ids: bool = true, "searchModIds";
        /// `@` also finds a mod by its other names.
        mod_aliases: bool = true, "searchModAliases";
        /// `@` also finds a mod by its first letters.
        short_mod_names: bool = false, "searchShortModNames";
        /// By the other names mods gave their ingredients.
        ingredient_aliases: bool = true, "searchIngredientAliases";
    }
    /// Both lists.
    lists: Lists = "lists" {
        /// What is behind them.
        background: BackgroundStyle = BackgroundStyle::None, "drawBackground" => "ingredientList"."drawBackground";
        /// Pages, or a scroll bar.
        navigation_mode: NavigationMode = NavigationMode::Paged, "navigationMode" => "ingredientList"."navigationMode";
        /// When the arrows show.
        navigation_visibility: NavigationVisibility = NavigationVisibility::Enabled, "navigationVisibility" => "ingredientList"."navigationVisibility", "ingredientList"."buttonNavigationVisibility";
        /// No bigger than what is in it.
        shrink_to_fit: bool = true, "shrinkToFit";
    }
    /// The list of ingredients.
    ingredient_list: IngredientList = "ingredientList" {
        /// Most rows.
        max_rows: i32 = 16, "maxRows", (1, 100);
        /// Most columns.
        max_columns: i32 = 9, "maxColumns", (2, 100);
        /// Left, middle or right.
        horizontal: HorizontalAlignment = HorizontalAlignment::Right, "horizontalAlignment";
        /// Top, middle or bottom.
        vertical: VerticalAlignment = VerticalAlignment::Top, "verticalAlignment";
        /// Which places it uses.
        layout: LayoutMode = LayoutMode::Rectangular, "layoutMode";
        /// Whether JEI's lists show at all.
        overlays: bool = true, "overlaysEnabled";
        /// What it is sorted by, first things first.
        sort_stages: Vec<IngredientSortStage> = vec![IngredientSortStage::ModName, IngredientSortStage::IngredientType, IngredientSortStage::CreativeMenu], "ingredientSortStages" => "sorting"."ingredientSortStages" as |raw| Some(old_list::<IngredientSortStage>(raw)?.write());
        /// Makes room for the messages at the top right.
        toast_reflow: bool = true, "toastReflowEnabled" => "appearance"."toastReflowEnabled";
        /// Small potion effects beside the inventory.
        compact_effects: bool = true, "compactInventoryEffects";
        /// Shows nothing until something is searched.
        hide_when_not_searching: bool = false, "hideIngredientsWhenNotSearching";
    }
    /// The list of bookmarks.
    bookmark_list: BookmarkList = "bookmarkList" {
        /// Most rows.
        max_rows: i32 = 16, "maxRows", (1, 100);
        /// Most columns.
        max_columns: i32 = 9, "maxColumns", (2, 100);
        /// Left, middle or right.
        horizontal: HorizontalAlignment = HorizontalAlignment::Left, "horizontalAlignment";
        /// Top, middle or bottom.
        vertical: VerticalAlignment = VerticalAlignment::Top, "verticalAlignment";
        /// Which places it uses.
        layout: LayoutMode = LayoutMode::Rectangular, "layoutMode";
        /// Where a new one goes.
        add_position: BookmarkAddPosition = BookmarkAddPosition::End, "addBookmarksToFrontEnabled" => "bookmarks"."addBookmarksToFrontEnabled";
        /// Bookmarking what a recipe makes bookmarks the recipe.
        output_as_recipe: bool = true, "bookmarkOutputAsRecipe" => "bookmarks"."bookmarkOutputAsRecipe";
        /// They can be dragged to another place.
        drag: bool = true, "dragToRearrangeBookmarksEnabled" => "bookmarks"."dragToRearrangeBookmarksEnabled";
        /// Shows the recipe at a bookmarked recipe.
        preview: bool = true, "bookmarkTooltipPreview" => "tooltips"."bookmarkTooltipPreview", "tooltips"."bookmarkTooltipFeatures" as |raw| had(raw, BookmarkTooltipFeature::Preview);
        /// Shows what the recipe needs.
        ingredients: bool = false, "bookmarkTooltipIngredients" => "tooltips"."bookmarkTooltipIngredients", "tooltips"."bookmarkTooltipFeatures" as |raw| had(raw, BookmarkTooltipFeature::Ingredients);
        /// Only while Shift is held.
        hold_shift: bool = true, "holdShiftToShowBookmarkTooltipFeatures" => "tooltips"."holdShiftToShowBookmarkTooltipFeatures";
    }
    /// The mouse.
    input: Input = "input" {
        /// Lists can be made bigger and smaller by dragging.
        gui_resize: bool = true, "guiResizeEnabled";
        /// How long to hold the mouse before something is dragged.
        drag_delay: i32 = 150, "dragDelayInMilliseconds", (0, 1000);
        /// Scrolls by dots, not by rows.
        smooth_scrolling: bool = true, "smoothScrollingEnabled";
        /// How many dots.
        smooth_scroll_rate: i32 = 9, "smoothScrollRate", (1, 50);
        /// Slots go through what fits in them.
        slot_cycling: bool = true, "recipeSlotCyclingEnabled";
    }
    /// The recipes' window.
    recipes: Recipes = "recipes" {
        /// Pages with what is in a tag.
        show_tag_recipes: bool = true, "showTagRecipesEnabled" => "cheating"."showTagRecipesEnabled";
        /// How high it can be.
        gui_height: i32 = 350, "recipeGuiHeight", (175, i32::MAX) => "appearance"."recipeGuiHeight";
        /// How wide it can be.
        gui_width: i32 = 198, "recipeGuiWidth", (198, i32::MAX);
        /// Most recipes beside each other.
        max_columns: i32 = 2, "maxRecipeGuiColumns", (1, 10);
        /// Pages, or a scroll bar.
        navigation_mode: RecipeNavigationMode = RecipeNavigationMode::Paged, "navigationMode";
        /// Bookmarked ones first.
        sort_bookmarks: bool = true, "recipeSortingBookmarks" => "sorting"."recipeSortingBookmarks", "sorting"."recipeSorterStages" as |raw| had(raw, RecipeSorterStage::Bookmarked);
        /// Those that can be made first.
        sort_craftable: bool = true, "recipeSortingCraftable" => "sorting"."recipeSortingCraftable", "sorting"."recipeSorterStages" as |raw| had(raw, RecipeSorterStage::Craftable);
        /// Shows all that is needed at what a recipe makes.
        ingredients_summary: bool = false, "enableRecipesGuiIngredientsSummary" => "tooltips"."enableRecipesGuiIngredientsSummary";
    }
    /// The words at the mouse.
    tooltips: Tooltips = "tooltips" {
        /// Which creative tabs something is in.
        creative_tabs: bool = false, "showCreativeTabNamesEnabled";
        /// What is in a tag.
        tag_content: bool = true, "tagContentTooltipEnabled";
        /// Not for a tag with one thing in it.
        hide_single_tag: bool = true, "hideSingleTagContentTooltipEnabled";
    }
    /// Looking things up.
    lookups: Lookups = "lookups" {
        /// A bucket also finds the recipes of what is in it.
        fluid_contents: bool = false, "lookupFluidContentsEnabled";
        /// A block also finds the pages of its block tags.
        block_tags: bool = true, "lookupBlockTagsEnabled";
        /// Shows what was looked up last.
        history: bool = false, "enabled" => "lookupHistory"."enabled";
        /// Most rows of it.
        history_rows: i32 = 2, "maxRows", (1, 7) => "lookupHistory"."maxRows";
        /// Most columns of it.
        history_columns: i32 = 9, "maxColumns", (2, 100);
        /// How many are kept.
        history_size: i32 = 100, "maxIngredients", (10, 1000) => "lookupHistory"."maxIngredients";
        /// Where it is.
        history_side: HistoryDisplaySide = HistoryDisplaySide::Left, "displaySide" => "lookupHistory"."displaySide";
    }
    /// Cheat mode.
    cheating: Cheating = "cheating" {
        /// How an item is given.
        give_mode: GiveMode = GiveMode::MousePickup, "giveMode";
        /// Shift and a number put an item in that place of the hotbar.
        hotbar_keys: bool = false, "cheatToHotbarUsingHotkeysEnabled";
        /// Also what isn't in the creative menu.
        show_hidden: bool = false, "showHiddenIngredients";
    }
    /// The rest.
    advanced: Advanced = "advanced" {
        /// Something that fails to draw shows an error, and the game goes on.
        catch_render_errors: bool = true, "catchRenderErrorsEnabled";
        /// Tells when a server sends no recipes.
        recipe_sync_warning: bool = true, "recipeSyncWarningEnabled";
    }
}

sheet! {
    /// `jei-debug.ini`.
    Debug, debug_entries;
    /// For makers of mods.
    debug: DebugPart = "debug" {
        /// Shows ingredients made for testing.
        ingredients: bool = false, "debugIngredientsEnabled" => "debug"."debugMode";
        /// Draws the edges of everything.
        guis: bool = false, "debugGuis";
        /// Writes every key and click to the log.
        inputs: bool = false, "debugInputs";
        /// Tells more at the mouse.
        info_tooltips: bool = false, "debugInfoTooltipsEnabled";
        /// Writes how big the search is to the log.
        suffix_tree: bool = false, "logSuffixTreeStats";
    }
}

/// A colour with a name, to search with.
#[derive(Clone, Debug, PartialEq)]
pub struct ColorName {
    /// Its name.
    pub name: String,
    /// The colour, 0xRRGGBB.
    pub color: u32,
}

impl Kind for ColorName {
    fn read(raw: &Raw, _: (i32, i32)) -> value::Reading<Self> {
        let Some(text) = raw.text() else { return value::Reading::wrong("Expected a scalar config value.") };
        let text = text.trim();
        let text = text.strip_prefix('"').and_then(|rest| rest.strip_suffix('"')).unwrap_or(text);
        let (name, color) = text.split_once(':').unwrap_or((text, "FFFFFF"));
        let name = name.trim();
        if name.is_empty() || name.contains(',') {
            return value::Reading::wrong("Color names must not be blank or contain ':' or ','.");
        }
        let color = color.trim_end();
        if color.is_empty() || color.len() > 6 || !color.bytes().all(|digit| digit.is_ascii_hexdigit()) {
            return value::Reading::wrong("Invalid color. Must be: an RGB color, such as 0xFF00FF");
        }
        value::Reading::right(Self { name: name.into(), color: u32::from_str_radix(color, 16).unwrap_or_default() })
    }
    fn write(&self) -> Raw {
        Raw::Text(format!("{}:{:06X}", self.name, self.color))
    }
    fn valid(_: (i32, i32)) -> String {
        "A non-blank color name".into()
    }
    fn choices(_: (i32, i32)) -> Vec<Raw> {
        Vec::new()
    }
}

/// `ChatFormatting`: a colour or a style for the mod names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum Formatting {
    Black, DarkBlue, DarkGreen, DarkAqua, DarkRed, DarkPurple, Gold, Gray, DarkGray, Blue, Green, Aqua, Red, LightPurple, Yellow, White,
    Obfuscated, Bold, Strikethrough, Underline, Italic,
}
names!(Formatting {
    Black = "BLACK", DarkBlue = "DARK_BLUE", DarkGreen = "DARK_GREEN", DarkAqua = "DARK_AQUA", DarkRed = "DARK_RED",
    DarkPurple = "DARK_PURPLE", Gold = "GOLD", Gray = "GRAY", DarkGray = "DARK_GRAY", Blue = "BLUE", Green = "GREEN",
    Aqua = "AQUA", Red = "RED", LightPurple = "LIGHT_PURPLE", Yellow = "YELLOW", White = "WHITE", Obfuscated = "OBFUSCATED",
    Bold = "BOLD", Strikethrough = "STRIKETHROUGH", Underline = "UNDERLINE", Italic = "ITALIC",
});

impl Formatting {
    /// The formatting of an old code such as the `9` of `§9`: `Some(None)` for the one that ends all.
    pub(crate) fn of_code(code: char) -> Option<Option<Self>> {
        use Formatting::*;
        const ALL: [Formatting; 21] =
            [Black, DarkBlue, DarkGreen, DarkAqua, DarkRed, DarkPurple, Gold, Gray, DarkGray, Blue, Green, Aqua, Red, LightPurple, Yellow, White, Obfuscated, Bold, Strikethrough, Underline, Italic];
        match code.to_ascii_lowercase() {
            'r' => Some(None),
            code => Some(Some(ALL["0123456789abcdefklmno".find(code)?])),
        }
    }
    /// `Style.applyFormat`.
    pub(crate) fn on(self, mut style: mod_api::text::TextStyle) -> mod_api::text::TextStyle {
        match self {
            Self::Obfuscated => style.obfuscated = Some(true),
            Self::Bold => style.bold = Some(true),
            Self::Strikethrough => style.strikethrough = Some(true),
            Self::Underline => style.underlined = Some(true),
            Self::Italic => style.italic = Some(true),
            color => {
                // A colour ends the styles before it.
                (style.obfuscated, style.bold, style.strikethrough, style.underlined, style.italic) = (Some(false), Some(false), Some(false), Some(false), Some(false));
                let Raw::Text(name) = color.write() else { return style };
                style.color = Some(name.to_ascii_lowercase());
            }
        }
        style
    }
}

sheet! {
    /// `jei-mod-id-format.ini`.
    ModNames, mod_name_entries;
    /// The mod's name in a tooltip.
    mod_name: ModNamePart = "modName" {
        /// Its colour and style. Nothing: no mod names.
        format: Vec<Formatting> = vec![Formatting::Blue, Formatting::Italic], "modNameFormat";
    }
}

sheet! {
    /// `jei-colors.ini`.
    Colors, color_entries;
    /// Searching by colour.
    colors: ColorsPart = "colors" {
        /// The names.
        search_colors: Vec<ColorName> = crate::color::default_names(), "searchColors";
    }
}

/// `LegacyModNameFormatSerializer`: `blue italic`, `[BLUE, ITALIC]` or nothing.
fn old_formats(text: &str) -> Option<Raw> {
    let mut text = text.trim();
    for (start, end) in [('[', ']'), ('"', '"')] {
        text = text.strip_prefix(start).and_then(|rest| rest.strip_suffix(end)).unwrap_or(text).trim();
    }
    let names: Vec<_> = if text.contains(',') { text.split(',').collect() } else { text.split_whitespace().collect() };
    let names: Vec<_> = names.into_iter().map(|name| name.trim().to_ascii_uppercase()).filter(|name| !name.is_empty()).collect();
    let none = names.is_empty();
    let all: Vec<_> = names.into_iter().filter_map(|name| Formatting::read(&Raw::Text(name), (0, 0)).value).collect();
    (none || !all.is_empty()).then(|| all.write())
}

/// `LegacyListSerializer` for the colours: `[White:EEEEEE, Cyan:00EEEE]`.
fn old_colors(text: &str) -> Option<Raw> {
    let text = text.trim();
    let text = match text.strip_prefix('[') {
        Some(rest) => rest.strip_suffix(']')?,
        None => text,
    };
    let names: Vec<_> = text.split(',').map(str::trim).filter(|name| !name.is_empty()).collect();
    let all: Vec<_> = names.iter().filter_map(|name| ColorName::read(&Raw::Text((*name).into()), (0, 0)).value).collect();
    (names.is_empty() || !all.is_empty()).then(|| all.write())
}

/// The files.
pub const CLIENT: Sheet<Config> = Sheet { name: "jei-client.ini", words: "jei.config.client", installed: true, entries: client_entries, older: None };
/// For makers of mods.
pub const DEBUG: Sheet<Debug> = Sheet { name: "jei-debug.ini", words: "jei.config.debug", installed: true, entries: debug_entries, older: None };
/// The mod names.
pub const MOD_NAMES: Sheet<ModNames> = Sheet { name: "jei-mod-id-format.ini", words: "jei.config.modIdFormat", installed: true, entries: mod_name_entries, older: Some(old_formats) };
/// The colours.
pub const COLORS: Sheet<Colors> = Sheet { name: "jei-colors.ini", words: "jei.config.colors", installed: true, entries: color_entries, older: Some(old_colors) };

static NOW: LazyLock<RwLock<Arc<Config>>> = LazyLock::new(Default::default);
static DEBUG_NOW: LazyLock<RwLock<Arc<Debug>>> = LazyLock::new(Default::default);
static COLORS_NOW: LazyLock<RwLock<Arc<Colors>>> = LazyLock::new(Default::default);

/// The settings as they are now.
pub fn get() -> Arc<Config> {
    NOW.read().unwrap_or_else(|e| e.into_inner()).clone()
}
/// Puts other settings in their place. Saving them is [`Sheet::save`].
pub fn put(config: Config) {
    *NOW.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(config);
}
static UNSAVED: AtomicBool = AtomicBool::new(false);
/// The player changed settings in the game: they count at once, and are written soon.
pub fn change(change: impl FnOnce(&mut Config)) {
    let mut config = (*get()).clone();
    change(&mut config);
    if config != *get() {
        put(config);
        UNSAVED.store(true, Ordering::Relaxed);
    }
}
/// Whether there is something to write, once.
pub fn take_unsaved() -> bool {
    UNSAVED.swap(false, Ordering::Relaxed)
}
/// The settings for makers of mods as they are now.
pub fn debug() -> Arc<Debug> {
    DEBUG_NOW.read().unwrap_or_else(|e| e.into_inner()).clone()
}
/// Puts others in their place.
pub fn put_debug(debug: Debug) {
    *DEBUG_NOW.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(debug);
}
/// The names of colours as they are now.
pub fn colors() -> Arc<Colors> {
    COLORS_NOW.read().unwrap_or_else(|e| e.into_inner()).clone()
}
/// Puts others in their place.
pub fn put_colors(colors: Colors) {
    *COLORS_NOW.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(colors);
}
