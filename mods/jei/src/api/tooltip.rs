//! Tooltips: `ITooltipBuilder`.
use super::{Context, TypedIngredient};
use mod_api::text::TextStyle;
use mod_api::{DrawContext, Text};
use std::sync::Arc;

/// A picture in a tooltip (`TooltipComponent`).
pub trait TooltipComponent: Send + Sync {
    /// How much room it takes.
    fn size(&self, cx: &Context) -> [i32; 2];
    /// Draws it with its left top corner at `x`, `y`.
    fn draw(&self, cx: &Context, draw: &mut dyn DrawContext, x: f32, y: f32);
    /// The same, for one that wants to know how large all of the tooltip is.
    fn draw_within(&self, cx: &Context, draw: &mut dyn DrawContext, x: f32, y: f32, _whole: [i32; 2]) {
        self.draw(cx, draw, x, y);
    }
}

/// A line of a tooltip.
#[derive(Clone)]
pub enum TooltipLine {
    /// Words.
    Text(Text),
    /// A picture.
    Component(Arc<dyn TooltipComponent>),
}

/// The lines of a tooltip, being made.
#[derive(Clone, Default)]
pub struct TooltipBuilder {
    /// The lines so far. A mod may change them.
    pub lines: Vec<TooltipLine>,
    /// What the tooltip is about: its mod's name goes below.
    pub ingredient: Option<TypedIngredient>,
    /// Lines that go below what other mods add, and above the mod's name.
    pub(crate) footer: Vec<TooltipLine>,
    /// Only its words are wanted, for searching. They are asked for often, so without the game's extras.
    pub(crate) for_search: bool,
}

impl TooltipBuilder {
    /// An empty one.
    pub fn new() -> Self {
        Self::default()
    }
    /// Adds a line.
    pub fn add(&mut self, text: Text) {
        self.lines.push(TooltipLine::Text(text));
    }
    /// Adds lines.
    pub fn add_all(&mut self, lines: impl IntoIterator<Item = Text>) {
        self.lines.extend(lines.into_iter().map(TooltipLine::Text));
    }
    /// Adds a picture.
    pub fn add_component(&mut self, component: impl TooltipComponent + 'static) {
        self.lines.push(TooltipLine::Component(Arc::new(component)));
    }
    /// Adds a grey line that names a key: `translation` with the key's name in bold.
    pub fn add_key_usage(&mut self, translation: &str, key: Text) {
        self.add(tooltip_key_usage(translation, key));
    }
    /// Says what the tooltip is about.
    pub fn set_ingredient(&mut self, ingredient: TypedIngredient) {
        self.ingredient = Some(ingredient);
    }
    /// Takes everything out.
    pub fn clear(&mut self) {
        self.ingredient = None;
        self.lines.clear();
    }
    /// Whether nothing would be shown.
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty() && self.footer.is_empty() && self.ingredient.is_none()
    }
    /// Its lines of words.
    pub fn texts(&self) -> impl Iterator<Item = &Text> {
        self.lines.iter().filter_map(|line| if let TooltipLine::Text(text) = line { Some(text) } else { None })
    }
}

pub(crate) fn tooltip_key_usage(translation: &str, key: Text) -> Text {
    let mut style = key.style.clone();
    style.bold = Some(true);
    let mut line = TextStyle::default();
    line.italic = Some(true);
    line.color = Some("gray".into());
    Text::translate(translation, vec![key.with_style(style)]).with_style(line)
}

/// `text` in a named colour.
pub fn colored(text: Text, color: &str) -> Text {
    let mut style = text.style.clone();
    style.color = Some(color.into());
    text.with_style(style)
}

/// `text` in a named colour and slanted.
pub fn colored_italic(text: Text, color: &str) -> Text {
    let mut style = text.style.clone();
    style.color = Some(color.into());
    style.italic = Some(true);
    text.with_style(style)
}
