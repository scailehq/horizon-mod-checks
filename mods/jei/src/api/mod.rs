//! JEI for other mods: everything a mod needs to add its own pages, ingredients, buttons and links.
//!
//! It follows JEI's own API (`mezz.jei.api`), with the same words, so that an original mod's plugin
//! can be carried over part by part. Start at [`Plugin`], and hand yours over with
//! [`register_plugin`].
#![warn(missing_docs)]

mod category;
mod display;
mod drawable;
mod focus;
mod gui;
mod ingredient;
mod layout;
mod plugin;
mod recipes;
mod slot;
mod tooltip;
mod transfer;
mod vanilla;
mod widgets;

pub use category::*;
pub use display::*;
pub use drawable::*;
pub use focus::*;
pub use gui::*;
pub use ingredient::*;
pub use layout::*;
pub use plugin::*;
pub use recipes::*;
pub use slot::*;
pub use tooltip::*;
pub use transfer::*;
pub use vanilla::*;
pub use widgets::*;

pub use crate::ingredients::Ingredients;
pub use crate::ingredients::subtypes::Subtypes;
pub use crate::jei::{Action, Jei, running};
pub use crate::list::keep::HideMode;
pub use crate::mod_names::ModNames;
pub use crate::overlay::{JeiKey, Overlay};
pub use crate::screens::ScreenHandlers;
pub use crate::transfer::{Operation, Request, Transfers};
use mod_api::{ClientHost, FluidKey, Identifier, ItemKey, Tag};
use std::sync::Arc;

/// The tag whose items and fluids recipe viewers leave out.
pub const HIDDEN_FROM_RECIPE_VIEWERS: &str = "c:hidden_from_recipe_viewers";

/// What JEI hands to every part of a plugin: the player's game, and JEI itself.
#[derive(Clone, Copy)]
pub struct Context<'a> {
    /// The player's game.
    pub host: &'a dyn ClientHost,
    /// JEI: its ingredients, recipes and settings (`IJeiHelpers` and `IJeiRuntime`).
    pub jei: &'a Jei,
}

/// `UidContext`: what two ingredients are compared for.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum UidContext {
    /// Its place in the list of ingredients.
    Ingredient,
    /// Looking up recipes.
    Recipe,
}

/// What makes an ingredient the same as another.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Uid {
    /// An item, whatever its data.
    Item(ItemKey),
    /// An item together with the data that makes it another one, such as a potion.
    ItemWith(ItemKey, Arc<Tag>),
    /// A fluid, whatever its data.
    Fluid(FluidKey),
    /// A fluid with the data that makes it another one.
    FluidWith(FluidKey, Arc<Tag>),
    /// Another mod's own.
    Other(Arc<str>),
}

/// A tag, and what it is a tag of.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct TagKey {
    /// The registry's path: `item`, `fluid` or `block`.
    pub registry: Arc<str>,
    /// The tag's name, without a `#`.
    pub id: Identifier,
}

impl TagKey {
    /// A tag of items.
    pub fn item(id: Identifier) -> Self {
        Self { registry: "item".into(), id }
    }
    /// A tag of fluids.
    pub fn fluid(id: Identifier) -> Self {
        Self { registry: "fluid".into(), id }
    }
    /// A tag of blocks.
    pub fn block(id: Identifier) -> Self {
        Self { registry: "block".into(), id }
    }
}

/// `RecipeIngredientRole`: what an ingredient does in a recipe.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum Role {
    /// It is used up.
    Input,
    /// It is made.
    Output,
    /// It is where the recipe happens.
    CraftingStation,
    /// It is only drawn.
    RenderOnly,
}

impl Role {
    /// Its name in JEI's own files.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Input => "INPUT",
            Self::Output => "OUTPUT",
            Self::CraftingStation => "CRAFTING_STATION",
            Self::RenderOnly => "RENDER_ONLY",
        }
    }
    /// The one with this name.
    pub fn named(name: &str) -> Option<Self> {
        [Self::Input, Self::Output, Self::CraftingStation, Self::RenderOnly].into_iter().find(|role| role.name() == name)
    }
}

/// A place on the screen: whole pixels, its left top corner and its size.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub struct Rect {
    /// Left.
    pub x: i32,
    /// Top.
    pub y: i32,
    /// Width.
    pub w: i32,
    /// Height.
    pub h: i32,
}

impl Rect {
    /// A rectangle; a size below zero counts as zero.
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w: if w < 0 { 0 } else { w }, h: if h < 0 { 0 } else { h } }
    }
    /// No width or no height.
    pub const fn is_empty(&self) -> bool {
        self.w == 0 || self.h == 0
    }
    /// The first pixel right of it.
    pub const fn right(&self) -> i32 {
        self.x + self.w
    }
    /// The first pixel below it.
    pub const fn bottom(&self) -> i32 {
        self.y + self.h
    }
    /// Whether the point is in it, its right and bottom edge not included.
    pub fn contains(&self, x: f64, y: f64) -> bool {
        x >= f64::from(self.x) && y >= f64::from(self.y) && x < f64::from(self.right()) && y < f64::from(self.bottom())
    }
    /// Whether two of them share a pixel.
    pub const fn intersects(&self, other: &Self) -> bool {
        !self.is_empty() && !other.is_empty() && other.right() > self.x && other.bottom() > self.y && self.right() > other.x && self.bottom() > other.y
    }
    /// The same size elsewhere.
    pub const fn at(self, x: i32, y: i32) -> Self {
        Self { x, y, ..self }
    }
    /// Moved.
    pub const fn offset(self, x: i32, y: i32) -> Self {
        Self { x: self.x + x, y: self.y + y, ..self }
    }
    /// Larger on every side.
    pub const fn expand(self, by: i32) -> Self {
        Self::new(self.x - by, self.y - by, self.w + 2 * by, self.h + 2 * by)
    }
    /// Smaller on every side, as far as it goes.
    pub const fn inset(self, by: i32) -> Self {
        let by = if by * 2 > self.w { self.w / 2 } else { by };
        let by = if by * 2 > self.h { self.h / 2 } else { by };
        Self::new(self.x + by, self.y + by, self.w - 2 * by, self.h - 2 * by)
    }
    /// Without `by` at the left.
    pub fn crop_left(self, by: i32) -> Self {
        let by = by.min(self.w);
        Self::new(self.x + by, self.y, self.w - by, self.h)
    }
    /// Without `by` at the right.
    pub fn crop_right(self, by: i32) -> Self {
        Self::new(self.x, self.y, self.w - by.min(self.w), self.h)
    }
    /// Without `by` at the top.
    pub fn crop_top(self, by: i32) -> Self {
        let by = by.min(self.h);
        Self::new(self.x, self.y + by, self.w, self.h - by)
    }
    /// Without `by` at the bottom.
    pub fn crop_bottom(self, by: i32) -> Self {
        Self::new(self.x, self.y, self.w, self.h - by.min(self.h))
    }
    /// Only the left `width`.
    pub fn keep_left(self, width: i32) -> Self {
        self.crop_right((self.w - width).max(0))
    }
    /// Only the right `width`.
    pub fn keep_right(self, width: i32) -> Self {
        self.crop_left((self.w - width).max(0))
    }
    /// Only the top `height`.
    pub fn keep_top(self, height: i32) -> Self {
        self.crop_bottom((self.h - height).max(0))
    }
    /// Only the bottom `height`.
    pub fn keep_bottom(self, height: i32) -> Self {
        self.crop_top((self.h - height).max(0))
    }
    /// As wide as another, and right above or below it.
    pub const fn match_x(self, other: Self) -> Self {
        Self::new(other.x, self.y, other.w, self.h)
    }
    /// The smallest one that holds both.
    pub fn union(self, other: Self) -> Self {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        Self::new(x, y, self.right().max(other.right()) - x, self.bottom().max(other.bottom()) - y)
    }
    /// The middle of it, `w` by `h`.
    pub fn center(self, w: i32, h: i32) -> Self {
        Self::new(self.x + round_half(self.w - w), self.y + round_half(self.h - h), w, h)
    }
    /// For the drawing calls.
    pub const fn f32(self) -> [f32; 4] {
        [self.x as f32, self.y as f32, self.w as f32, self.h as f32]
    }
}

/// `Math.round(value / 2f)`: halves go up.
pub(crate) fn round_half(value: i32) -> i32 {
    (value as f32 / 2.0 + 0.5).floor() as i32
}

/// `HorizontalAlignment`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum HorizontalAlignment {
    /// At the left.
    #[default]
    Left,
    /// In the middle.
    Center,
    /// At the right.
    Right,
}

impl HorizontalAlignment {
    /// Where something `width` wide starts in `available` pixels.
    pub fn x(self, available: i32, width: i32) -> i32 {
        match self {
            Self::Left => 0,
            Self::Center => round_half(available - width),
            Self::Right => available - width,
        }
    }
}

/// `VerticalAlignment`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum VerticalAlignment {
    /// At the top.
    #[default]
    Top,
    /// In the middle.
    Center,
    /// At the bottom.
    Bottom,
}

impl VerticalAlignment {
    /// Where something `height` high starts in `available` pixels.
    pub fn y(self, available: i32, height: i32) -> i32 {
        match self {
            Self::Top => 0,
            Self::Center => round_half(available - height),
            Self::Bottom => available - height,
        }
    }
}
