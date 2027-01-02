//! Which things a book or a research means, `AssociatedItemMatcher` and `ResearchItemMatcher`.
use crate::ids;
use crate::json::{self, Result, Value};
use crate::model::Known;
use mod_api::text::TextHover;
use mod_api::{Compound, Host, ItemKey, ItemStack, Tag, Text};

/// `HoverEvent.ShowItem` of a thing.
pub fn hover(host: &dyn Host, stack: &ItemStack) -> TextHover {
    let saved = stack.to_nbt(host).unwrap_or_default();
    TextHover::Item {
        id: stack.item().id(host).to_string(),
        count: stack.count(),
        components: saved.get(&"components".into()).cloned(),
    }
}

/// The thing back from it.
pub fn hovered(host: &dyn Host, id: &str, count: u32, components: Option<&Tag>) -> Option<ItemStack> {
    let mut saved = Compound::new();
    saved.insert("id".into(), Tag::String(id.into()));
    saved.insert("count".into(), Tag::Int(count as i32));
    if let Some(components) = components {
        saved.insert("components".into(), components.clone());
    }
    ItemStack::from_nbt(host, &saved)
}

/// `ItemParser`: `minecraft:stone[custom_name="a",!lore]` as the game saves such a thing. Whatever stands behind it doesn't
/// matter.
pub fn given(text: &str) -> Result<String> {
    let end = text.find(|letter: char| !(letter.is_ascii_lowercase() || letter.is_ascii_digit() || "_.-/:".contains(letter)));
    let (id, rest) = text.split_at(end.unwrap_or(text.len()));
    let id = ids::parse(id).map_err(|_| format!("Unknown item '{id}'"))?;
    let mut all = Vec::new();
    if let Some(rest) = rest.strip_prefix('[') {
        let part = |part: &str| -> Result<String> {
            let part = part.trim();
            if let Some(gone) = part.strip_prefix('!') {
                return Ok(format!("\"!{}\":{{}}", ids::parse(gone.trim())?));
            }
            let (name, value) = part.split_once('=').ok_or("Expected '='")?;
            Ok(format!("\"{}\":{}", ids::parse(name.trim())?, value.trim()))
        };
        let (mut start, mut deep, mut quote, mut skip, mut closed) = (0, 0, None, false, false);
        for (at, letter) in rest.char_indices() {
            if std::mem::take(&mut skip) {
                continue;
            }
            match letter {
                '\\' if quote.is_some() => skip = true,
                '"' | '\'' if quote.is_none() => quote = Some(letter),
                letter if quote == Some(letter) => quote = None,
                _ if quote.is_some() => {}
                ']' if deep == 0 => {
                    if !rest[start..at].trim().is_empty() {
                        all.push(part(&rest[start..at])?);
                    }
                    closed = true;
                    break;
                }
                ',' if deep == 0 => {
                    all.push(part(&rest[start..at])?);
                    start = at + 1;
                }
                '[' | '{' => deep += 1,
                ']' | '}' => deep -= 1,
                _ => {}
            }
        }
        if !closed {
            return Err("Expected ']'".to_owned());
        }
    }
    Ok(format!("{{id:\"{id}\",count:1,components:{{{}}}}}", all.join(",")))
}

/// What a kind of item is without anything changed on it.
pub type Defaults<'a> = &'a dyn Fn(ItemKey, &str) -> Option<Tag>;

/// `ItemStack.get`: a component of a thing, its own or that of its kind.
pub fn component(stack: &ItemStack, id: &str, defaults: Defaults) -> Option<Tag> {
    let nothing = Compound::new();
    let own = stack.components().map_or(&nothing, |components| components.as_nbt());
    match own.get(&id.into()) {
        Some(value) => Some(value.clone()),
        None if own.contains_key(&format!("!{id}").as_str().into()) => None,
        None => defaults(stack.item(), id),
    }
}

/// `isDamageableItem`, and not broken yet.
pub fn wears(stack: &ItemStack, defaults: Defaults) -> bool {
    let there = |id: &str| component(stack, id, defaults);
    let Some(Tag::Int(most)) = there("minecraft:max_damage") else { return false };
    there("minecraft:unbreakable").is_none() && there("minecraft:damage").is_some() && (stack.damage() as i32) < most
}

/// `ItemStackTemplate.matches`: the same item, and every component that the template names is the same.
pub fn fits(template: &ItemStack, stack: &ItemStack, defaults: Defaults) -> bool {
    if !template.same_item(stack) {
        return false;
    }
    if template.damage_component().is_some_and(|damage| stack.damage() != damage) {
        return false;
    }
    let Some(wanted) = template.components() else { return true };
    wanted.as_nbt().iter().all(|(id, value)| {
        let id = id.to_string_lossy();
        let there = |id: &str| component(stack, id, defaults);
        match id.strip_prefix('!') {
            Some(id) => there(id).is_none(),
            None => there(&id).as_ref() == Some(value),
        }
    })
}

/// `Either<ItemStackTemplate, Ingredient>`: what belongs to an entry or a page.
#[derive(Clone, Debug, PartialEq)]
pub enum Associated {
    Stack(ItemStack),
    /// Everything that fits.
    Any(Vec<ItemStack>),
}

impl Associated {
    pub fn read(value: &Value, known: &dyn Known) -> Result<Associated> {
        match known.stack(value) {
            Ok(stack) => Ok(Associated::Stack(stack)),
            Err(why) => match known.ingredient(value) {
                Ok(all) => Ok(Associated::Any(all)),
                Err(other) => Err(format!("{why} {other}")),
            },
        }
    }

    pub fn list(json: &json::Object, known: &dyn Known) -> Result<Vec<Associated>> {
        json::list(json, "associated_items")?.iter().map(|item| Associated::read(item, known)).collect()
    }

    pub fn fits(&self, stack: &ItemStack, defaults: Defaults) -> bool {
        match self {
            Associated::Stack(template) => fits(template, stack, defaults),
            Associated::Any(all) => all.iter().any(|one| fits(one, stack, defaults)),
        }
    }

    pub fn stacks(&self) -> &[ItemStack] {
        match self {
            Associated::Stack(stack) => std::slice::from_ref(stack),
            Associated::Any(all) => all,
        }
    }
}

/// `ResearchItemMatcher`.
#[derive(Clone, Debug, PartialEq)]
pub enum Matcher {
    Stack(ItemStack),
    Tag { id: String, items: Vec<ItemStack> },
}

impl Matcher {
    pub fn read(value: &Value, known: &dyn Known) -> Result<Matcher> {
        if let Ok(stack) = known.stack(value) {
            return Ok(Matcher::Stack(stack));
        }
        let id = json::id(json::object(value), "tag")?;
        // A tag that isn't there has nothing in it.
        let items = known.ingredient(&Value::String(format!("#{id}"))).unwrap_or_default();
        Ok(Matcher::Tag { id, items })
    }

    pub fn fits(&self, stack: &ItemStack, defaults: Defaults) -> bool {
        match self {
            Matcher::Stack(template) => fits(template, stack, defaults),
            Matcher::Tag { items, .. } => items.iter().any(|item| item.same_item(stack)),
        }
    }

    /// `displayStack`.
    pub fn shown(&self) -> Option<&ItemStack> {
        match self {
            Matcher::Stack(stack) => Some(stack),
            Matcher::Tag { items, .. } => items.first(),
        }
    }

    /// `displayName`.
    pub fn name(&self, hover_name: &dyn Fn(&ItemStack) -> Text) -> Text {
        match self {
            Matcher::Stack(stack) => hover_name(stack),
            Matcher::Tag { id, .. } => {
                Text::translate_with_fallback(ids::description("tag.item", id), format!("#{id}"), Vec::new())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thing_is_read_as_in_a_command() {
        let saved = |inside: &str| Ok(format!("{{id:\"minecraft:stone\",count:1,components:{{{inside}}}}}"));
        assert_eq!(given("stone"), saved(""));
        assert_eq!(given("minecraft:stone[]"), saved(""));
        assert_eq!(given("stone[!lore, damage=3]"), saved("\"!minecraft:lore\":{},\"minecraft:damage\":3"));
        assert_eq!(given("stone[a:b={c:[1,2],d:\"],\"}]x"), saved("\"a:b\":{c:[1,2],d:\"],\"}"));
        assert!(given("stone[damage=3").is_err() && given("stone[damage]").is_err());
    }
}
