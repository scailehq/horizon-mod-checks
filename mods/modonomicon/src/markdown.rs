//! Makes the paragraphs of a page out of its Markdown: `BookTextRenderer`, `ComponentRenderer` and the link renderers.
//!
//! Only what the original draws is drawn: code, quotes, pictures and HTML leave nothing behind there either.
use crate::i18n;
use crate::ids;
use crate::uri;
use crate::json::Result;
use crate::model::Book;
use crate::model::link::{Books, CommandLink, Link, PatchouliLink};
use crate::model::problem::Problems;
use comrak::nodes::{AstNode, ListDelimType, ListType, NodeList, NodeValue};
use mod_api::text::{TextClick, TextHover, TextStyle};
use mod_api::{ItemStack, Tag, Text};

/// Blue, for links without a colour of their own.
const LINK: &str = "#5555FF";
/// `ITEM_LINK_COLOR`.
const ITEM: &str = "#029E5A";
/// The click of a link that our own screens open, `ClickEvent.OpenFile` in the original.
const OPEN: &str = "modonomicon:open";

/// One paragraph, or one line of a list.
#[derive(Clone, Debug, PartialEq)]
pub struct Paragraph {
    pub text: Text,
    pub item: Option<Item>,
}

/// `ListItemContents`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub indent: String,
    /// Its number or dot.
    pub prefix: Option<Text>,
}

/// What the texts of a book need from the game.
pub struct Pen<'a> {
    pub book: &'a Book,
    pub books: Books<'a>,
    pub problems: &'a Problems,
    /// An item as `/give` reads it, and its name.
    pub item: &'a dyn Fn(&str) -> Result<(ItemStack, String)>,
    /// The hover of an item.
    pub hover: &'a dyn Fn(&ItemStack) -> TextHover,
    /// The font of the book, or the game's own where the book's can't write the language.
    pub font: String,
}

/// Something went wrong in a link: what Java calls it, and what it says.
struct Wrong(String);

impl From<String> for Wrong {
    fn from(why: String) -> Wrong {
        Wrong(format!("java.lang.IllegalArgumentException: {why}"))
    }
}

struct List {
    indent: String,
    /// The dot of a list without numbers.
    marker: Option<char>,
    count: usize,
    after: char,
}

struct Writer<'a> {
    pen: &'a Pen<'a>,
    done: Vec<Paragraph>,
    now: Paragraph,
    style: TextStyle,
    lists: Vec<List>,
}

/// The parser looks past every `~` and `+` around a `*` once it knows them, which the original's doesn't. So it only
/// hears of them in a text that has them.
fn options(text: &str) -> comrak::Options<'static> {
    let mut options = comrak::Options::default();
    options.extension.strikethrough = text.contains('~');
    options.extension.insert = text.contains("++");
    options
}

fn empty() -> Text {
    Text::literal("")
}

/// The place that a click on a text of ours goes to.
pub fn target(click: &TextClick) -> Option<String> {
    match click {
        TextClick::RunCommand(command) => Some(command.clone()),
        TextClick::OpenUrl(url) => Some(url.clone()),
        TextClick::Custom { id, payload: Some(Tag::String(place)) } if id == OPEN => Some(place.to_string_lossy()),
        _ => None,
    }
}

fn open(place: &str) -> TextClick {
    TextClick::Custom { id: OPEN.to_owned(), payload: Some(Tag::String(place.into())) }
}

/// A link such as `entry://...`, for a page of another mod. It works and looks like the ones in a text.
pub fn link(place: &str, hover: Text) -> TextStyle {
    let mut style = TextStyle::default();
    (style.click, style.hover) = (Some(open(place)), Some(TextHover::Text(Box::new(hover))));
    style
}

/// `TextColor.parseColor` of `#` and what follows it.
fn color(text: &str) -> Option<String> {
    let number = i64::from_str_radix(text, 16).ok()?;
    (0..=0xFF_FFFF).contains(&number).then(|| format!("#{number:06X}"))
}

impl Pen<'_> {
    /// `BookTextRenderer.render`.
    pub fn write(&self, markdown: &str) -> Vec<Paragraph> {
        let arena = comrak::Arena::new();
        let root = comrak::parse_document(&arena, markdown, &options(markdown));
        let mut style = TextStyle::default();
        style.font = Some(self.font.clone());
        let now = Paragraph { text: empty(), item: None };
        let mut writer = Writer { pen: self, done: Vec::new(), now, style, lists: Vec::new() };
        writer.node(root);
        if !writer.is_empty() {
            writer.finish();
        }
        writer.done
    }
}

impl Writer<'_> {
    /// What stands behind a `[{}](name)`.
    fn replacement(&self, name: &str, text: Option<&str>) -> Option<String> {
        let mut macros = self.pen.book.macros.iter().filter(|_| !name.is_empty() && text == Some("{}"));
        macros.find(|(id, _)| id == name).map(|(_, text)| text.clone())
    }

    fn is_empty(&self) -> bool {
        self.now.text.children.is_empty() && self.now.item.as_ref().is_none_or(|item| item.prefix.is_none())
    }

    /// `finalizeCurrentComponent`.
    fn finish(&mut self) {
        let item = self.lists.last().map(|list| Item { indent: list.indent.clone(), prefix: None });
        self.done.push(std::mem::replace(&mut self.now, Paragraph { text: empty(), item }));
    }

    fn add(&mut self, text: Text) {
        self.now.text.children.push(text);
    }

    fn children<'a>(&mut self, node: &'a AstNode<'a>) {
        for child in node.children() {
            self.node(child);
        }
    }

    /// Everything in `node` with one thing of the style changed.
    fn styled<'a>(&mut self, node: &'a AstNode<'a>, part: fn(&mut TextStyle) -> &mut Option<bool>) {
        let before = part(&mut self.style).unwrap_or(false);
        *part(&mut self.style) = Some(true);
        self.children(node);
        *part(&mut self.style) = Some(before);
    }

    fn node<'a>(&mut self, node: &'a AstNode<'a>) {
        let data = node.data();
        match &data.value {
            NodeValue::Document | NodeValue::Heading(_) => self.children(node),
            NodeValue::Paragraph => {
                if self.lists.is_empty() && (!self.is_empty() || !self.done.is_empty()) {
                    if !self.is_empty() {
                        self.finish();
                    }
                    self.add(Text::literal("\n"));
                }
                self.children(node);
            }
            NodeValue::List(list) => self.list(node, list),
            NodeValue::Item(_) => self.item(node),
            NodeValue::Emph(_) => self.styled(node, |style| &mut style.italic),
            NodeValue::Strong(_) => self.styled(node, |style| &mut style.bold),
            NodeValue::Strikethrough(_) => self.styled(node, |style| &mut style.strikethrough),
            NodeValue::Insert => self.styled(node, |style| &mut style.underlined),
            NodeValue::SoftBreak => self.add(Text::literal(" ")),
            NodeValue::LineBreak => self.add(Text::literal("\n")),
            NodeValue::Text(text) => {
                let mut style = self.style.clone();
                let color = self.pen.book.theme.text_color;
                style.color.get_or_insert_with(|| format!("#{:06X}", color & 0xFF_FFFF));
                self.add(Text::translate(text.to_string(), Vec::new()).with_style(style));
            }
            NodeValue::Link(link) => self.link(node, &link.url),
            _ => {}
        }
    }

    fn list<'a>(&mut self, node: &'a AstNode<'a>, list: &NodeList) {
        self.lists.push(List {
            indent: self.lists.last().map_or_else(String::new, |outer| format!("{}   ", outer.indent)),
            marker: (list.list_type == ListType::Bullet).then_some(list.bullet_char as char),
            count: list.start,
            after: if list.delimiter == ListDelimType::Paren { ')' } else { '.' },
        });
        self.children(node);
        self.lists.pop();
        let is_item = |node: Option<&'a AstNode<'a>>| node.is_some_and(|node| matches!(node.data().value, NodeValue::Item(_)));
        let parent = node.parent();
        if !(is_item(parent) && is_item(parent.and_then(|parent| parent.next_sibling()))) {
            self.finish();
        }
    }

    fn item<'a>(&mut self, node: &'a AstNode<'a>) {
        self.finish();
        let depth = self.lists.len();
        let Some(list) = self.lists.last() else { return };
        let prefix = match list.marker {
            Some(marker) => format!("{}{marker} ", list.indent),
            None => format!("{}{}{} ", list.indent, list.count, list.after),
        };
        let mut style = TextStyle::default();
        style.font = self.style.font.clone();
        self.now.item.get_or_insert_default().prefix = Some(Text::translate(prefix, Vec::new()).with_style(style));
        self.children(node);
        self.lists[depth - 1].count += 1;
    }

    fn link<'a>(&mut self, node: &'a AstNode<'a>, place: &str) {
        if let Err(Wrong(why)) = self.good_link(node, place) {
            let problems = self.pen.problems;
            let blocks = !self.pen.book.open_with_wrong_links;
            problems.link(format!("Failed to parse markdown link '{place}'"), why, blocks);
            let hover = Text::translate(i18n::HOVER_LINK_ERROR, vec![Text::literal(place)]).with_style(named("red"));
            self.linked(node, Some("red"), None, TextHover::Text(Box::new(hover)), None);
        }
    }

    /// A link with its click and hover. `color` wins from the colour of the text only when it is an error.
    fn linked<'a>(&mut self, node: &'a AstNode<'a>, color: Option<&str>, click: Option<TextClick>, hover: TextHover, name: Option<&str>) {
        let before = self.style.color.clone();
        if let Some(color) = color {
            self.style.color = Some(color.to_owned());
        }
        self.style.click = click;
        self.style.hover = Some(hover);
        self.children(node);
        if let Some(name) = name {
            self.add(Text::translate(name, Vec::new()).with_style(self.style.clone()));
        }
        self.style.color = before;
        self.style.click = None;
        self.style.hover = None;
    }

    fn good_link<'a>(&mut self, node: &'a AstNode<'a>, place: &str) -> std::result::Result<(), Wrong> {
        let Pen { book, books, problems, .. } = *self.pen;
        let first = node.first_child().and_then(|child| match &child.data().value {
            NodeValue::Text(text) => Some(text.to_string()),
            _ => None,
        });
        if first.as_deref() == Some("#") {
            self.style.color = match place {
                "" => None,
                _ => Some(color(place).ok_or_else(|| {
                    Wrong(format!("java.lang.IllegalStateException: Could not parse color {place}"))
                })?),
            };
            return Ok(());
        }
        let or = |own: &str, style: &TextStyle| style.color.is_none().then(|| own.to_owned());
        let words = |text: Text| TextHover::Text(Box::new(text));
        let context = |kind: &str| problems.context(Some(format!("{kind}: {place}, \n{}", problems.place())));
        let own = or(LINK, &self.style);
        if Link::is(place) {
            context("Link");
            let link = Link::read(Some(&book.id), place, books, problems);
            let name = link.map(|link| {
                let found = books(&link.book);
                let found = found.as_deref().unwrap_or(book);
                let category = link.category.as_ref().and_then(|id| found.category(id)).map(|there| there.name.clone());
                let entry = link.entry.as_ref().and_then(|id| found.entry(id)).map(|there| there.name.clone());
                entry.or(category).unwrap_or_else(|| found.name.clone())
            });
            if let Err(why) = name {
                problems.context(None);
                return Err(why.into());
            }
            let hover = Text::translate(i18n::HOVER_BOOK_LINK, vec![Text::translate(name?, Vec::new())]);
            self.linked(node, own.as_deref(), Some(open(place)), words(hover), None);
            problems.context(None);
        } else if let Some(item) = place.strip_prefix("item://") {
            context("Item Link");
            let (stack, name) = (self.pen.item)(item).map_err(|why| Wrong(format!("java.lang.RuntimeException: {why}")))?;
            let own = or(ITEM, &self.style);
            let name = node.last_child().is_none().then_some(name);
            self.linked(node, own.as_deref(), Some(open(place)), (self.pen.hover)(&stack), name.as_deref());
            problems.context(None);
        } else if PatchouliLink::is(place) {
            context("Link");
            let link = PatchouliLink::read(place, problems)?;
            let dots = |text: &str| text.replace([':', '/'], ".");
            let name = format!("patchouli.{}.{}.name", dots(&link.book), dots(ids::path(&link.entry)));
            let hover = Text::translate(i18n::HOVER_BOOK_LINK, vec![Text::translate(name, Vec::new())]);
            self.linked(node, own.as_deref(), Some(open(place)), words(hover), None);
            problems.context(None);
        } else if let Some(text) = self.replacement(place, first.as_deref()) {
            self.add(Text::translate(text, Vec::new()));
        } else if CommandLink::is(place) {
            context("Link");
            CommandLink::read(Some(&book.id), place, books)?;
            let hover = Text::translate(i18n::HOVER_COMMAND_LINK, Vec::new()).with_style(named("white"));
            self.linked(node, own.as_deref(), Some(TextClick::RunCommand(place.to_owned())), words(hover), None);
            problems.context(None);
        } else {
            uri::check(place)?;
            let hover = Text::translate(i18n::HOVER_HTTP_LINK, vec![Text::literal(place)]);
            self.linked(node, own.as_deref(), Some(TextClick::OpenUrl(place.to_owned())), words(hover), None);
        }
        Ok(())
    }
}

/// A style with only a colour that has a name.
pub fn named(color: &str) -> TextStyle {
    let mut style = TextStyle::default();
    style.color = Some(color.to_owned());
    style
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the parser made, for `tools/markdown` to compare with the original's own.
    fn tree<'a>(node: &'a AstNode<'a>, out: &mut String) {
        let data = node.data();
        let name = match &data.value {
            NodeValue::Document => "doc".to_owned(),
            NodeValue::Heading(_) => "head".to_owned(),
            NodeValue::Paragraph => "par".to_owned(),
            NodeValue::List(list) if list.list_type == ListType::Bullet => format!("dots {}", list.bullet_char as char),
            NodeValue::List(list) => {
                format!("numbers {}{}", list.start, if list.delimiter == ListDelimType::Paren { ')' } else { '.' })
            }
            NodeValue::Item(_) => "item".to_owned(),
            NodeValue::Emph(_) => "em".to_owned(),
            NodeValue::Strong(_) => "strong".to_owned(),
            NodeValue::Strikethrough(_) => "strike".to_owned(),
            NodeValue::Insert => "ins".to_owned(),
            NodeValue::SoftBreak => "soft".to_owned(),
            NodeValue::LineBreak => "hard".to_owned(),
            NodeValue::Text(text) => format!("text {text:?}"),
            NodeValue::Link(link) => format!("link {:?}", link.url),
            _ => return out.push_str("(other)"),
        };
        out.push_str(&format!("({name}"));
        node.children().for_each(|child| tree(child, out));
        out.push(')');
    }

    /// `MARKDOWN_IN` has one text in each line, as a JSON string.
    #[test]
    #[ignore = "only for comparing with the original's parser"]
    fn trees() {
        let texts = std::fs::read_to_string(std::env::var("MARKDOWN_IN").unwrap()).unwrap();
        let mut out = String::new();
        for line in texts.lines() {
            let text: String = serde_json::from_str(line).unwrap();
            let arena = comrak::Arena::new();
            tree(comrak::parse_document(&arena, &text, &options(&text)), &mut out);
            out.push('\n');
        }
        std::fs::write(std::env::var("MARKDOWN_OUT").unwrap(), out).unwrap();
    }
}
