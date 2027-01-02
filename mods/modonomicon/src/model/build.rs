//! What happens to a book once the world is there, `Book.build`: names are looked up and mistakes are found.
use super::page::{Drawn, Laid, Page, PageKind, RecipeKind, Shown, Slot};
use super::problem::Problems;
use super::{Book, EntryKind, Words};
use crate::api::{RecipePage, View};
use crate::markdown::Paragraph;
use crate::json::Result;
use mod_api::{ItemStack, Text};
use std::sync::Arc;

/// What the world knows.
pub trait World {
    fn recipe(&self, id: &str) -> Option<Arc<Shown>>;
    /// The same for a page of another mod, which can show something without a recipe too.
    fn recipe_on(&self, _page: &dyn RecipePage, _id: Option<&str>, _second: bool) -> Option<Arc<Shown>> {
        None
    }
    fn recipe_kind(&self, id: &str) -> Option<String>;
    fn hover_name(&self, stack: &ItemStack) -> Text;
    /// The translation key of a kind of entity.
    fn entity_name(&self, id: &str) -> Option<String>;
    fn has_multiblock(&self, id: &str) -> bool;
    fn say(&self, text: &Text) -> String;
}

/// `EntityUtil.splitNameAndNBT`.
pub fn entity_parts(text: &str) -> (&str, String) {
    let Some(at) = text.find('{').filter(|at| *at > 0) else {
        return (text, String::new());
    };
    let mut data = String::new();
    let mut before = None;
    for letter in text[at..].chars() {
        // `'` becomes `"`, and `\'` stays a `'`.
        match letter {
            '\'' if before == Some('\\') => {
                data.pop();
                data.push('\'');
            }
            '\'' if before.is_some() => data.push('"'),
            _ => data.push(letter),
        }
        before = Some(letter);
    }
    (&text[..at], data)
}

/// Bold and in the colour of titles.
pub fn as_title(mut text: Text, color: u32) -> Text {
    text.style.bold = Some(true);
    text.style.color = Some(format!("#{:06X}", color & 0xFF_FFFF));
    text
}

pub fn title(key: &str, color: u32) -> Words {
    Words::Ready(as_title(Text::translate(key, Vec::new()), color))
}

impl Book {
    /// An error is what stops the original's work on this book.
    pub fn build(&mut self, world: &dyn World, problems: &Problems) -> Result<()> {
        let color = self.theme.title_color;
        for at in 0..self.categories.len() {
            let category = self.categories[at].clone();
            problems.at(|place| place.category = Some(category.id.clone()));
            for id in &category.entries {
                problems.at(|place| place.entry = Some(id.clone()));
                self.build_entry(id, color, world, problems)?;
                problems.at(|place| place.entry = None);
            }
            if let Some(open) = category.entry_to_open.filter(|open| !category.entries.contains(open)) {
                let id = &category.id;
                problems.wrong(format!("EntryToOpen \"{open}\" in Category \"{id}\" does not exist."));
            }
            problems.at(|place| place.category = None);
        }
        Ok(())
    }

    fn build_entry(&mut self, id: &str, color: u32, world: &dyn World, problems: &Problems) -> Result<()> {
        let Some(entry) = self.entries.get(id) else { return Ok(()) };
        let mut entry = (**entry).clone();
        entry.parents.retain(|parent| {
            let there = self.entries.contains_key(&parent.entry);
            if !there {
                let parent = &parent.entry;
                problems.wrong(format!(
                    "Entry \"{id}\" has a parent that does not exist in this book: \"{parent}\". This parent will be ignored"
                ));
            }
            there
        });
        let missing = |what: &str, id: &str| {
            problems.wrong(format!("{what} \"{id}\" does not exist in this book. Set to null."));
        };
        if let Some(command) = entry.first_read_command.take_if(|command| !self.commands.contains_key(command)) {
            missing("Command to run on first read", &command);
        }
        match &mut entry.kind {
            EntryKind::CategoryLink(open) => {
                if let Some(open) = open.take_if(|open| self.category(open).is_none()) {
                    missing("Category to open", &open);
                }
            }
            EntryKind::EntryLink(open) => {
                if let Some(open) = open.take_if(|open| !self.entries.contains_key(open)) {
                    missing("Entry to open", &open);
                }
            }
            EntryKind::Content { pages, tabs, .. } => {
                let all = pages.iter_mut().chain(tabs.iter_mut().map(|tab| &mut Arc::make_mut(tab).page));
                for (number, page) in all.enumerate() {
                    problems.at(|place| place.page = Some(number));
                    Arc::make_mut(page).build(color, world)?;
                    problems.at(|place| place.page = None);
                }
            }
        }
        self.entries.insert(id.to_owned(), Arc::new(entry));
        Ok(())
    }

    /// `prerenderMarkdown`: every text that isn't a component yet. `render` makes paragraphs of a text.
    pub fn render(
        &mut self,
        say: &dyn Fn(&Text) -> String,
        render: &dyn Fn(&str, &Problems) -> Result<Vec<Paragraph>>,
        problems: &Problems,
    ) {
        let color = self.theme.title_color;
        let made = |words: &mut Words| -> Result<()> {
            if let Words::Key(key) = words {
                let lines = render(&say(&Text::translate(key.clone(), Vec::new())), problems)?;
                *words = Words::Rendered { key: std::mem::take(key), lines };
            }
            Ok(())
        };
        if let Err(why) = made(&mut self.description) {
            // The whole book stops here.
            problems.failed(format!("Failed to render markdown for book '{}'", self.id), &why);
            return;
        }
        for category in &mut self.categories {
            problems.at(|place| place.category = Some(category.id.clone()));
            if let Err(why) = made(&mut category.description) {
                problems.failed(format!("Failed to render markdown for book '{}'", self.id), &why);
                return;
            }
            for id in &category.entries {
                let Some(entry) = self.entries.get_mut(id) else { continue };
                problems.at(|place| place.entry = Some(id.clone()));
                if let EntryKind::Content { pages, tabs, .. } = &mut Arc::make_mut(entry).kind {
                    let all = pages.iter_mut().chain(tabs.iter_mut().map(|tab| &mut Arc::make_mut(tab).page));
                    let done = all.enumerate().try_for_each(|(number, page)| {
                        problems.at(|place| place.page = Some(number));
                        Arc::make_mut(page).render(color, &made)?;
                        problems.at(|place| place.page = None);
                        Ok(())
                    });
                    if let Err(why) = done {
                        let book = &self.id;
                        let why: String = why;
                        problems.failed(format!("Failed to render markdown in book '{book}' for entry '{id}'"), &why);
                    }
                }
                problems.at(|place| place.entry = None);
            }
            problems.at(|place| place.category = None);
        }
    }
}

/// The name of what a recipe makes. Nothing is air.
fn name_of(stack: Option<&ItemStack>, world: &dyn World) -> Text {
    stack.map_or_else(|| Text::translate("block.minecraft.air", Vec::new()), |stack| world.hover_name(stack))
}

impl Page {
    fn build(&mut self, color: u32, world: &dyn World) -> Result<()> {
        let empty = |words: &Words| words.is_empty(&|text| world.say(text));
        match &mut self.kind {
            PageKind::Entity { entity, .. } if empty(&self.title) => {
                let name = world.entity_name(entity_parts(entity).0).ok_or("No value present")?;
                self.title = title(&name, color);
            }
            PageKind::Multiblock { multiblock, .. } if !world.has_multiblock(multiblock) => {
                return Err(format!("Invalid multiblock id {multiblock}"));
            }
            PageKind::Spotlight { item } if empty(&self.title) => {
                self.title = Words::Ready(as_title(name_of(item.stacks().first(), world), color));
            }
            PageKind::Recipe { kind, second_title, slots, icon } => {
                for (at, slot) in slots.iter_mut().enumerate() {
                    if let Drawn::There(page) = kind {
                        slot.shown = world.recipe_on(&*page.0, slot.recipe.as_deref(), at == 1);
                    }
                    let Some(id) = &slot.recipe else { continue };
                    if let Drawn::Here(_) = kind {
                        slot.shown = world.recipe(id);
                    }
                    slot.kind = world.recipe_kind(id);
                    if slot.shown.is_none() {
                        crate::log::warn(&format!("Recipe ResourceKey[minecraft:recipe / {id}] not found."));
                    }
                }
                let [first, second] = slots;
                if *kind == Drawn::Here(RecipeKind::Viewer) {
                    let there = |slot: &Slot| slot.recipe.is_some() || slot.attribute.asks();
                    if !there(first) && there(second) {
                        first.recipe = second.recipe.take();
                        first.shown = second.shown.take();
                        first.attribute = std::mem::take(&mut second.attribute);
                        // The original looks for the kind after this.
                        first.kind = second.kind.take();
                    }
                } else if first.shown.is_none() {
                    first.shown = second.shown.take();
                }
                *icon = first.shown.as_ref().and_then(|shown| match (&*kind, &shown.laid) {
                    (Drawn::There(page), Laid::Own(data)) => {
                        page.0.icon(&View { result: shown.result.clone(), data: data.0.clone() })
                    }
                    _ => shown.result.first().cloned(),
                });
                for (words, slot) in [(&mut self.title, &*first), (&mut *second_title, &*second)] {
                    if let Some(shown) = slot.shown.as_ref().filter(|_| empty(words)) {
                        *words = Words::Ready(as_title(name_of(shown.result.first(), world), color));
                    }
                }
                if self.title == *second_title {
                    *second_title = Words::default();
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn render(&mut self, color: u32, made: &dyn Fn(&mut Words) -> Result<()>) -> Result<()> {
        let titled = |words: &mut Words| {
            if let Words::Key(key) = words {
                *words = title(key, color);
            }
        };
        match &mut self.kind {
            PageKind::Empty => return Ok(()),
            PageKind::Text { markdown_title: true, .. } => made(&mut self.title)?,
            PageKind::Recipe { second_title, .. } => {
                titled(&mut self.title);
                titled(second_title);
            }
            _ => titled(&mut self.title),
        }
        made(&mut self.text)
    }

    /// `matchesQuery`: `query` is in small letters. `name` is the name of an item, without what a player called it.
    pub fn matches(&self, query: &str, say: &dyn Fn(&Text) -> String, name: &dyn Fn(&ItemStack) -> String) -> bool {
        let has = |words: &Words| words.say(say).to_lowercase().contains(query);
        match &self.kind {
            PageKind::Empty => false,
            PageKind::Recipe { second_title, .. } => has(&self.title) || has(second_title) || has(&self.text),
            PageKind::Spotlight { item } => {
                has(&self.title)
                    || item.stacks().iter().any(|stack| name(stack).to_lowercase().contains(query))
                    || has(&self.text)
            }
            _ => has(&self.title) || has(&self.text),
        }
    }
}
