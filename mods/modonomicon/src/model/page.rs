//! The pages of an entry, `BookPage`, and its side tabs.
use super::condition::Condition;
use super::{Icon, Known, Words};
use crate::api::RecipePage;
use crate::items::Associated;
use crate::json::{self, Object, Result, Value, names, need, object, or};
use mod_api::{ItemStack, Text};
use std::any::Any;
use std::fmt;
use std::sync::Arc;

names! {
    /// `ImageDisplayMode`.
    ImageSize { Default = "default", Wide = "wide", Small = "small" }
}
names! {
    /// `ImageScaleMode`.
    ImageScale { Fit = "scale_to_fit", Actual = "actual_size" }
}
names! {
    /// `EntryTabSide`.
    Side { Left = "left", Right = "right" }
}
names! {
    /// The pages that show a recipe.
    RecipeKind {
        Crafting = "crafting_recipe",
        Smelting = "smelting_recipe",
        Smoking = "smoking_recipe",
        Blasting = "blasting_recipe",
        Campfire = "campfire_cooking_recipe",
        Stonecutting = "stonecutting_recipe",
        Smithing = "smithing_recipe",
        Viewer = "viewer_recipe",
    }
}

/// `RecipeAttribute`: what a recipe viewer is asked for.
#[derive(Clone, Debug, PartialEq)]
pub struct Attribute {
    pub scale: f32,
    pub background: bool,
    pub input: Vec<ItemStack>,
    pub output: Vec<ItemStack>,
    pub workstation: Vec<ItemStack>,
}

impl Default for Attribute {
    fn default() -> Attribute {
        Attribute { scale: 1.0, background: true, input: Vec::new(), output: Vec::new(), workstation: Vec::new() }
    }
}

impl Attribute {
    fn read(json: &Object, name: &str, known: &dyn Known) -> Result<Attribute> {
        if !json.contains_key(name) {
            return Ok(Attribute::default());
        }
        let json = json::need_object(json, name)?;
        let stacks = |name: &str| -> Result<Vec<ItemStack>> {
            let all = json::list(json, name)?.iter().map(|one| {
                let one = object(one);
                match need::<String>(one, "type")?.as_str() {
                    "item_stack" => known.stack(one.get("value").ok_or("No key value")?),
                    kind => Err(format!("Unsupported ingredient type: {kind}")),
                }
            });
            all.collect()
        };
        Ok(Attribute {
            scale: or(json, "scale", 1.0)?,
            background: or(json, "background", true)?,
            input: stacks("input")?,
            output: stacks("output")?,
            workstation: stacks("workstation")?,
        })
    }

    pub fn asks(&self) -> bool {
        !(self.input.is_empty() && self.output.is_empty() && self.workstation.is_empty())
    }
}

/// What fits in one place of a recipe.
pub type Fitting = Vec<ItemStack>;

/// Where the things of a recipe lie.
#[derive(Clone, Debug, PartialEq)]
pub enum Laid {
    Shaped { width: usize, height: usize, slots: Vec<Option<Fitting>> },
    Shapeless(Vec<Fitting>),
    /// `craftingRequirements`' first one.
    One(Fitting),
    /// Template, base and addition.
    Smithing([Fitting; 3]),
    /// What a page of another mod knows of it.
    Own(Own<dyn Any + Send + Sync>),
}

/// Something of another mod. It is only the same as itself.
pub struct Own<T: ?Sized>(pub Arc<T>);

impl<T: ?Sized> Clone for Own<T> {
    fn clone(&self) -> Own<T> {
        Own(self.0.clone())
    }
}

impl<T: ?Sized> PartialEq for Own<T> {
    fn eq(&self, other: &Own<T>) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl<T: ?Sized> fmt::Debug for Own<T> {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        to.write_str("Own")
    }
}

/// Who draws the recipes of a page.
#[derive(Clone, Debug, PartialEq)]
pub enum Drawn {
    Here(RecipeKind),
    /// `PageRendererRegistry`: another mod.
    There(Own<dyn RecipePage>),
}

/// `RecipeDisplayEntry`: a recipe as the game shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub laid: Laid,
    pub result: Fitting,
    pub station: Fitting,
}

/// One of the two recipes on a page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Slot {
    pub recipe: Option<String>,
    pub shown: Option<Arc<Shown>>,
    pub attribute: Attribute,
    /// The kind of recipe, for a recipe viewer.
    pub kind: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PageKind {
    Text { markdown_title: bool, separator: bool },
    Empty,
    Entity { entity: String, scale: f32, offset: f32, rotate: bool, rotation: f32 },
    Image { pictures: Vec<String>, border: bool, legacy: bool, size: ImageSize, scale: ImageScale },
    Multiblock { multiblock: String, button: bool },
    Recipe { kind: Drawn, second_title: Words, slots: [Slot; 2], icon: Option<ItemStack> },
    Spotlight { item: Associated },
    Scholarship { stage: Option<String> },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub id: String,
    /// `entity_name`, `multiblock_name` and `title1` too.
    pub title: Words,
    pub text: Words,
    pub condition: Condition,
    pub associated: Vec<Associated>,
    pub auto_scale: Option<bool>,
    pub page_split: Option<bool>,
    pub kind: PageKind,
}

impl Page {
    pub fn read(json: &Object, known: &dyn Known) -> Result<Page> {
        let name = json::id(json, "type")?;
        let need_words = |name: &str| Words::need(json, name, known);
        let maybe_words = |name: &str| Words::maybe(json, name, known);
        let kind = name.strip_prefix("modonomicon:").unwrap_or(&name);
        let (title, text, kind) = match kind {
            "text" => (
                need_words("title")?,
                need_words("text")?,
                PageKind::Text {
                    markdown_title: or(json, "use_markdown_in_title", false)?,
                    separator: or(json, "show_title_separator", false)?,
                },
            ),
            "empty" => (Words::default(), Words::default(), PageKind::Empty),
            "entity" => (
                need_words("entity_name")?,
                need_words("text")?,
                PageKind::Entity {
                    entity: need(json, "entity_id")?,
                    scale: or(json, "scale", 1.0)?,
                    offset: or(json, "offset", 0.0)?,
                    rotate: or(json, "rotate", true)?,
                    rotation: or(json, "default_rotation", -45.0)?,
                },
            ),
            "image" => {
                if !json.contains_key("images") {
                    return Err("No key images".to_owned());
                }
                let pictures = json::list(json, "images")?.iter();
                let pictures = pictures.map(|id| <json::Id as json::Read>::read("images", id).map(|id| id.0));
                (
                    need_words("title")?,
                    need_words("text")?,
                    PageKind::Image {
                        pictures: pictures.collect::<Result<_>>()?,
                        border: or(json, "border", false)?,
                        legacy: or(json, "use_legacy_rendering", false)?,
                        size: or(json, "display_mode", ImageSize::Default)?,
                        scale: or(json, "image_scale_mode", ImageScale::Fit)?,
                    },
                )
            }
            "multiblock" => (
                need_words("multiblock_name")?,
                need_words("text")?,
                PageKind::Multiblock {
                    multiblock: json::id(json, "multiblock_id")?,
                    button: or(json, "show_visualize_button", false)?,
                },
            ),
            "spotlight" => (
                need_words("title")?,
                need_words("text")?,
                PageKind::Spotlight { item: Associated::read(json.get("item").ok_or("No key item")?, known)? },
            ),
            "scholarship" => (
                maybe_words("title")?,
                maybe_words("text")?,
                PageKind::Scholarship { stage: json::maybe(json, "stage")? },
            ),
            _ => {
                let kind = match RecipeKind::by_name(kind) {
                    Some(kind) => Drawn::Here(kind),
                    None => Drawn::There(Own(known.page(&name, json).ok_or_else(|| format!("Unknown book page type {name}"))??)),
                };
                let slot = |recipe: &str, attribute: &str| -> Result<Slot> {
                    let attribute = match kind {
                        Drawn::Here(RecipeKind::Viewer) => Attribute::read(json, attribute, known)?,
                        _ => Attribute::default(),
                    };
                    Ok(Slot { recipe: json::maybe_id(json, recipe)?, attribute, ..Slot::default() })
                };
                let slots = [slot("recipe_id_1", "recipe1")?, slot("recipe_id_2", "recipe2")?];
                let second_title = maybe_words("title2")?;
                (
                    maybe_words("title1")?,
                    maybe_words("text")?,
                    PageKind::Recipe { kind, second_title, slots, icon: None },
                )
            }
        };
        Ok(Page {
            id: need(json, "id")?,
            title,
            text,
            condition: Condition::maybe(json, "condition", known)?,
            associated: Associated::list(json, known)?,
            auto_scale: json::maybe(json, "auto_scale")?,
            page_split: json::maybe(json, "allow_page_split")?,
            kind,
        })
    }

    /// `BookPageWithSplit`: these two kinds never go on another page.
    fn may_split(&self) -> bool {
        !matches!(self.kind, PageKind::Empty | PageKind::Scholarship { .. })
    }

    /// `isSplitEnabled`.
    pub fn splits(&self, book: &super::Book) -> bool {
        self.may_split() && self.page_split.unwrap_or(book.page_split)
    }

    /// `isAutoScaleEnabled`.
    pub fn scales(&self, book: &super::Book) -> bool {
        !self.may_split() || !self.splits(book) && self.auto_scale.unwrap_or(book.auto_scale)
    }

    /// `getTabIcon`.
    pub fn icon(&self) -> Option<&ItemStack> {
        match &self.kind {
            PageKind::Recipe { icon, .. } => icon.as_ref(),
            PageKind::Spotlight { item: Associated::Stack(stack) } => Some(stack),
            _ => None,
        }
    }
}

/// `BookEntryTab`.
#[derive(Clone, Debug, PartialEq)]
pub struct Tab {
    pub id: Option<String>,
    pub page: Arc<Page>,
    pub icon: Option<Icon>,
    pub title: Option<Text>,
    pub side: Side,
    pub anchor: Option<String>,
    pub condition: Condition,
    pub sort: i32,
}

impl Tab {
    pub fn read(json: &Object, known: &dyn Known) -> Result<Tab> {
        let given = |name: &str| json.get(name).filter(|value| !matches!(value, Value::Null));
        Ok(Tab {
            id: json::maybe(json, "id")?,
            page: Arc::new(Page::read(json::need_object(json, "page")?, known)?),
            icon: given("icon").map(|icon| Icon::read(icon, known)).transpose()?,
            title: given("title").map(|title| known.text(title)).transpose()?,
            side: or(json, "side", Side::Right)?,
            anchor: json::maybe(json, "anchor")?,
            condition: Condition::maybe(json, "condition", known)?,
            sort: or(json, "sort_number", -1)?,
        })
    }
}
