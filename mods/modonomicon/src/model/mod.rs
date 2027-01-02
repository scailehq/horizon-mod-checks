//! A book and what is in it, as its files say: `Book`, `BookCategory`, `BookEntry` and so on.
pub mod build;
pub mod condition;
pub mod demo;
pub mod link;
pub mod load;
pub mod page;
pub mod problem;
pub mod theme;

use crate::api::RecipePage;
use crate::ids::own;
use crate::items::Associated;
use crate::markdown::Paragraph;
use crate::json::{self, Object, Read, Result, Value, names, need, object, or};
use crate::order;
use crate::research::tooltip::{self, Line};
use condition::Condition;
use mod_api::{ItemStack, Text};
use page::{Page, Tab};
use std::collections::HashMap;
use std::sync::Arc;
use theme::{Buttons, Sprite, Theme};

/// What the game knows, for reading a book. `Player`s and worlds aren't needed for that.
pub trait Known {
    /// `ItemStackTemplate.CODEC`.
    fn stack(&self, value: &Value) -> Result<ItemStack>;
    /// `Ingredient.CODEC`, as every item that fits.
    fn ingredient(&self, value: &Value) -> Result<Vec<ItemStack>>;
    /// `ComponentSerialization.CODEC`.
    fn text(&self, value: &Value) -> Result<Text>;
    /// `BuiltInRegistries.ITEM.getValue`: air when there is no such item.
    fn plain(&self, id: &str) -> Option<ItemStack>;
    fn has_mod(&self, id: &str) -> bool;
    /// A page of a kind that another mod added.
    fn page(&self, _kind: &str, _json: &Object) -> Option<Result<Arc<dyn RecipePage>>> {
        None
    }
}

names! {
    /// `BookDisplayMode`.
    Display { Node = "node", Index = "index" }
}
names! {
    /// `BookLockedCategoryDisplay`.
    Locked { Hidden = "hidden", ShowAsLocked = "show_as_locked" }
}
names! {
    /// `PageDisplayMode`.
    Pages { Double = "double_page", Single = "single_page" }
}
names! {
    /// `ScholarshipDisplay`: where an entry shows what has to be done for it.
    Scholarship { FirstPage = "first_page", TrailingPage = "trailing_page", Pages = "pages", None = "none" }
}
names! {
    /// `BookBackgroundRenderingMode`.
    Backdrop { Repeat = "repeat", Scale = "scale", Fit = "fit" }
}
names! {
    /// `EntryNameRenderType`.
    NamePlace { None = "none", Left = "left", Right = "right", Top = "top", Bottom = "bottom" }
}

/// `BookTextHolder`: a text that still has to be made of a translation, or one that is ready.
#[derive(Clone, Debug, PartialEq)]
pub enum Words {
    Key(String),
    Ready(Text),
    /// `RenderedBookTextHolder`: paragraphs that were made of Markdown, and the key they came from.
    Rendered { key: String, lines: Vec<Paragraph> },
}

impl Default for Words {
    fn default() -> Words {
        Words::Key(String::new())
    }
}

impl Words {
    pub fn read(value: &Value, known: &dyn Known) -> Result<Words> {
        match value {
            Value::Array(_) | Value::Object(_) => known.text(value).map(Words::Ready),
            _ => String::read("text", value).map(Words::Key),
        }
    }

    pub fn need(json: &Object, name: &str, known: &dyn Known) -> Result<Words> {
        json.get(name).map_or_else(|| Err(format!("No key {name}")), |value| Words::read(value, known))
    }

    pub fn maybe(json: &Object, name: &str, known: &dyn Known) -> Result<Words> {
        json.get(name).map_or_else(|| Ok(Words::default()), |value| Words::read(value, known))
    }

    /// `isEmpty`. `say` translates a text.
    pub fn is_empty(&self, say: &dyn Fn(&Text) -> String) -> bool {
        match self {
            Words::Key(key) => key.is_empty(),
            Words::Ready(text) => say(text).is_empty(),
            Words::Rendered { lines, .. } => lines.is_empty(),
        }
    }

    /// `getString`.
    pub fn say(&self, say: &dyn Fn(&Text) -> String) -> String {
        match self {
            Words::Key(key) | Words::Rendered { key, .. } => say(&Text::translate(key.clone(), Vec::new())),
            Words::Ready(text) => say(text),
        }
    }
}

/// `BookIcon`.
#[derive(Clone, Debug, PartialEq)]
pub enum Icon {
    /// None is air.
    Item(Option<ItemStack>),
    Picture { file: String, size: [i32; 2] },
}

impl Icon {
    pub fn read(value: &Value, known: &dyn Known) -> Result<Icon> {
        let Value::Object(json) = value else {
            let id = json::Id::read("icon", value)?.0;
            return Ok(match crate::ids::path(&id).ends_with(".png") {
                true => Icon::Picture { file: id, size: [16; 2] },
                false => Icon::Item(known.plain(&id)),
            });
        };
        if json.contains_key("texture") {
            return Ok(Icon::Picture {
                file: json::id(json, "texture")?,
                size: [or(json, "width", 16)?, or(json, "height", 16)?],
            });
        }
        known
            .stack(value)
            .map(|stack| Icon::Item(Some(stack)))
            .map_err(|why| format!("BookIcon must have either item or texture defined.{value} {why}"))
    }
}

/// `BookCategoryBackgroundParallaxLayer`.
#[derive(Clone, Debug, PartialEq)]
pub struct Parallax {
    pub picture: String,
    pub speed: f32,
    pub vanish_zoom: f32,
    pub mode: Backdrop,
    pub overscan: f32,
}

/// `BookCommand`.
#[derive(Clone, Debug, PartialEq)]
pub struct Command {
    pub id: String,
    pub command: String,
    pub max_uses: i32,
    pub quiet: bool,
    pub failure: Option<String>,
    pub success: Option<String>,
    pub entries: Vec<String>,
}

impl Command {
    pub fn read(id: &str, json: &Object) -> Result<Command> {
        let entries = json::list(json, "allowed_entries")?.iter();
        Ok(Command {
            id: id.to_owned(),
            command: need(json, "command")?,
            max_uses: or(json, "max_uses", 1)?,
            quiet: or(json, "suppress_output", false)?,
            failure: json::maybe(json, "failure_message")?,
            success: json::maybe(json, "success_message")?,
            entries: entries.map(|id| json::Strict::read("allowed_entries", id).map(|id| id.0)).collect::<Result<_>>()?,
        })
    }
}

/// `BookEntryParent`.
#[derive(Clone, Debug, PartialEq)]
pub struct Parent {
    pub entry: String,
    pub arrow: bool,
    pub line: bool,
    pub reversed: bool,
}

/// `BookEntryNameStyle`.
#[derive(Clone, Debug, PartialEq)]
pub struct NameStyle {
    pub place: NamePlace,
    pub before_unlock: bool,
    pub background_color: u32,
    pub background: Sprite,
    pub text_color: u32,
}

/// `BookEntryResearch`.
#[derive(Clone, Debug, PartialEq)]
pub struct EntryResearch {
    pub node: String,
    pub display: Option<Scholarship>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum EntryKind {
    Content { pages: Vec<Arc<Page>>, tabs: Vec<Arc<Tab>>, research: Option<EntryResearch> },
    CategoryLink(Option<String>),
    EntryLink(Option<String>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: String,
    pub category: String,
    /// Only those that are in the book, once it is built.
    pub parents: Vec<Parent>,
    pub at: [i32; 2],
    pub name: String,
    pub description: String,
    pub icon: Icon,
    pub background: Sprite,
    pub condition: Condition,
    pub marker: Sprite,
    pub marker_condition: Condition,
    pub hide_while_locked: bool,
    pub any_parent_shows: bool,
    pub sort: i32,
    pub name_style: NameStyle,
    pub associated: Vec<Associated>,
    pub first_read_command: Option<String>,
    pub kind: EntryKind,
}

/// `ExtraCodecs.STRING_ARGB_COLOR`: a number, or `#AARRGGBB`.
fn argb(json: &Object, name: &str) -> Result<u32> {
    match json.get(name) {
        None => Ok(u32::MAX),
        Some(Value::String(text)) => text
            .strip_prefix('#')
            .filter(|digits| digits.len() == 8)
            .and_then(|digits| u32::from_str_radix(digits, 16).ok())
            .ok_or_else(|| format!("Not a color code: {text}")),
        Some(value) => i32::read(name, value).map(|color| color as u32),
    }
}

impl Entry {
    pub fn read(json: &Object, known: &dyn Known) -> Result<Entry> {
        let parents = json::list(json, "parents")?.iter().map(|parent| {
            let parent = object(parent);
            Ok(Parent {
                entry: json::strict(parent, "entry")?,
                arrow: or(parent, "draw_arrow", true)?,
                line: or(parent, "line_enabled", true)?,
                reversed: or(parent, "line_reversed", false)?,
            })
        });
        let style = match json.get("name_style") {
            Some(_) => json::need_object(json, "name_style")?,
            None => object(&Value::Null),
        };
        let kind = json::id(json, "type")?;
        let kind = match kind.as_str() {
            "modonomicon:content" => EntryKind::Content {
                pages: read_all(json, "pages", |page| Page::read(page, known))?,
                tabs: read_all(json, "tabs", |tab| Tab::read(tab, known))?,
                research: match json.get("research") {
                    Some(_) => {
                        let research = json::need_object(json, "research")?;
                        Some(EntryResearch {
                            node: json::id(research, "node")?,
                            display: json::maybe(research, "scholarship_display")?,
                        })
                    }
                    None => None,
                },
            },
            "modonomicon:category_link" => EntryKind::CategoryLink(Some(json::id(json, "category_to_open")?)),
            "modonomicon:entry_link" => EntryKind::EntryLink(Some(json::id(json, "entry_to_open")?)),
            _ => return Err(format!("Unknown book entry type {kind}")),
        };
        Ok(Entry {
            id: json::id(json, "id")?,
            category: json::strict(json, "category")?,
            parents: parents.collect::<Result<_>>()?,
            at: [need(json, "x")?, need(json, "y")?],
            name: need(json, "name")?,
            description: or(json, "description", String::new())?,
            icon: Icon::read(json.get("icon").ok_or("No key icon")?, known)?,
            background: Sprite::maybe(json, "background")?,
            condition: Condition::maybe(json, "condition", known)?,
            marker: Sprite::maybe(json, "marker")?,
            marker_condition: Condition::maybe(json, "marker_condition", known)?,
            hide_while_locked: or(json, "hide_while_locked", false)?,
            any_parent_shows: or(json, "show_when_any_parent_unlocked", false)?,
            sort: or(json, "sort_number", -1)?,
            name_style: NameStyle {
                place: or(style, "render_name", NamePlace::None)?,
                before_unlock: or(style, "show_name_before_unlock", false)?,
                background_color: argb(style, "name_background_color")?,
                background: Sprite::maybe(style, "name_background")?,
                text_color: argb(style, "name_text_color")?,
            },
            associated: Associated::list(json, known)?,
            first_read_command: json::maybe_id(json, "command_to_run_on_first_read")?,
            kind,
        })
    }

    pub fn pages(&self) -> &[Arc<Page>] {
        match &self.kind {
            EntryKind::Content { pages, .. } => pages,
            _ => &[],
        }
    }

    pub fn tabs(&self) -> &[Arc<Tab>] {
        match &self.kind {
            EntryKind::Content { tabs, .. } => tabs,
            _ => &[],
        }
    }

    pub fn research(&self) -> Option<&EntryResearch> {
        match &self.kind {
            EntryKind::Content { research, .. } => research.as_ref(),
            _ => None,
        }
    }

    pub fn is_content(&self) -> bool {
        matches!(self.kind, EntryKind::Content { .. })
    }

    /// `getPageNumberForId`.
    pub fn page_number(&self, id: &str) -> Option<usize> {
        self.pages().iter().position(|page| page.id == id)
    }
}

fn read_all<T>(json: &Object, name: &str, read: impl Fn(&Object) -> Result<T>) -> Result<Vec<Arc<T>>> {
    json::list(json, name)?.iter().map(|one| read(object(one)).map(Arc::new)).collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Category {
    pub id: String,
    pub name: String,
    pub icon: Icon,
    pub description: Words,
    pub display: Display,
    pub sort: i32,
    pub background: String,
    pub background_size: [i32; 2],
    pub max_scroll: [i32; 2],
    pub background_zoom: f32,
    pub background_mode: Backdrop,
    pub background_overscan: f32,
    pub parallax: Vec<Parallax>,
    pub condition: Condition,
    pub show_button: bool,
    pub locked: Option<Locked>,
    pub button: Option<Buttons>,
    pub entry_to_open: Option<String>,
    pub open_entry_once: bool,
    /// In the order of the original's map.
    pub entries: Vec<String>,
}

impl Category {
    pub fn read(id: &str, json: &Object, known: &dyn Known) -> Result<Category> {
        let layers = json::list(json, "background_parallax_layers")?.iter().map(|layer| {
            let layer = object(layer);
            Ok(Parallax {
                picture: json::id(layer, "background")?,
                speed: or(layer, "speed", 0.5)?,
                vanish_zoom: or(layer, "vanishZoom", -1.0)?,
                mode: or(layer, "background_rendering_mode", Backdrop::Repeat)?,
                overscan: or(layer, "background_overscan", 1.1)?,
            })
        });
        let mode: String = or(json, "background_rendering_mode", "repeat".to_owned())?;
        Ok(Category {
            id: id.to_owned(),
            name: need(json, "name")?,
            icon: Icon::read(json.get("icon").ok_or("Missing icon")?, known)?,
            description: Words::maybe(json, "description", known)?,
            display: or(json, "display_mode", Display::Node)?,
            sort: or(json, "sort_number", -1)?,
            background: json::id_or(json, "background", &own("textures/gui/dark_slate_seamless.png"))?,
            background_size: [or(json, "background_width", 512)?, or(json, "background_height", 512)?],
            max_scroll: [or(json, "max_scroll_x", 512)?, or(json, "max_scroll_y", 512)?],
            background_zoom: or(json, "background_texture_zoom_multiplier", 1.0)?,
            background_mode: Backdrop::by_name(&mode).unwrap_or(Backdrop::Repeat),
            background_overscan: or(json, "background_overscan", 1.1)?,
            parallax: layers.collect::<Result<_>>()?,
            condition: Condition::maybe(json, "condition", known)?,
            show_button: or(json, "show_category_button", true)?,
            locked: json::maybe(json, "locked_category_display")?,
            button: match json.get("category_button_sprite") {
                Some(_) => Some(Buttons::read(json::need_object(json, "category_button_sprite")?)?),
                None => None,
            },
            entry_to_open: json::maybe_strict(json, "entry_to_open")?,
            open_entry_once: or(json, "open_entry_to_open_only_once", true)?,
            entries: Vec::new(),
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Book {
    pub id: String,
    pub name: String,
    pub description: Words,
    pub tooltip: String,
    pub creative_tab: String,
    pub model: String,
    pub turn_page_sound: String,
    pub make_item: bool,
    pub custom_item: Option<String>,
    pub badge: Option<ItemStack>,
    pub font: String,
    pub theme: Theme,
    display: Display,
    locked: Option<Locked>,
    pub scholarship: Scholarship,
    /// The lines over a scholarship button.
    pub scholarship_tooltip: Option<Vec<Line>>,
    pub leaflet_entry: Option<String>,
    pub pages: Pages,
    pub auto_scale: bool,
    pub page_split: bool,
    pub open_with_wrong_links: bool,
    pub show_recently_unlocked: bool,
    pub macros: Vec<(String, String)>,
    /// In the order of the original's maps.
    pub categories: Vec<Category>,
    pub entries: HashMap<String, Arc<Entry>>,
    pub commands: HashMap<String, Command>,
}

impl Book {
    pub fn read(id: &str, json: &Object, theme: Theme, known: &dyn Known) -> Result<Book> {
        Ok(Book {
            id: id.to_owned(),
            name: need(json, "name")?,
            description: Words::maybe(json, "description", known)?,
            tooltip: or(json, "tooltip", String::new())?,
            creative_tab: or(json, "creative_tab", "misc".to_owned())?,
            model: json::id_or(json, "model", &own("modonomicon_purple"))?,
            turn_page_sound: json::id_or(json, "turn_page_sound", &own("turn_page"))?,
            make_item: or(json, "generate_book_item", true)?,
            custom_item: json::maybe_id(json, "custom_book_item")?,
            badge: json.get("associated_item_badge").map(|badge| known.stack(badge)).transpose()?,
            font: json::id_or(json, "font", &own("default"))?,
            theme,
            display: or(json, "display_mode", Display::Node)?,
            locked: json::maybe(json, "locked_category_display")?,
            scholarship: or(json, "default_scholarship_display", Scholarship::FirstPage)?,
            scholarship_tooltip: json.get("default_scholarship_tooltip").map(tooltip::read).transpose()?,
            leaflet_entry: json::maybe_strict(json, "leaflet_entry")?,
            pages: or(json, "page_display_mode", Pages::Double)?,
            auto_scale: or(json, "default_auto_scale", true)?,
            page_split: or(json, "default_allow_page_split", false)?,
            open_with_wrong_links: or(json, "allow_open_book_with_invalid_links", false)?,
            show_recently_unlocked: or(json, "show_recently_unlocked", true)?,
            macros: Vec::new(),
            categories: Vec::new(),
            entries: HashMap::new(),
            commands: HashMap::new(),
        })
    }

    pub fn category(&self, id: &str) -> Option<&Category> {
        self.categories.iter().find(|category| category.id == id)
    }

    pub fn entry(&self, id: &str) -> Option<&Arc<Entry>> {
        self.entries.get(id)
    }

    pub fn entries_of<'a>(&'a self, category: &'a Category) -> impl Iterator<Item = &'a Arc<Entry>> {
        category.entries.iter().filter_map(|id| self.entries.get(id))
    }

    /// Every entry in the order of the original's map of them.
    pub fn entries_in_order(&self) -> Vec<&Arc<Entry>> {
        let all = self.categories.iter().flat_map(|category| self.entries_of(category));
        let all = order::open_hash_map(all.map(|entry| (entry.id.clone(), entry)).collect());
        all.into_iter().map(|entry| entry.1).collect()
    }

    pub fn categories_sorted(&self) -> Vec<&Category> {
        let mut all: Vec<&Category> = self.categories.iter().collect();
        all.sort_by_key(|category| category.sort);
        all
    }

    pub fn is_leaflet(&self) -> bool {
        self.leaflet_entry.is_some()
    }

    pub fn display(&self) -> Display {
        if self.is_leaflet() { Display::Index } else { self.display }
    }

    /// `getEffectiveLockedCategoryDisplay` of a category.
    pub fn locked_display(&self, category: &Category) -> Locked {
        category.locked.or(self.locked).unwrap_or(match self.display() {
            Display::Index => Locked::ShowAsLocked,
            Display::Node => Locked::Hidden,
        })
    }

    pub fn scholarship_of(&self, entry: &Entry) -> Scholarship {
        entry.research().and_then(|research| research.display).unwrap_or(self.scholarship)
    }
}
