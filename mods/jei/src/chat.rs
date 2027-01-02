//! Links to ingredients in the chat: `JeiChatItemLinks` and `JeiChatItemLinkRecipeLookup`.
//!
//! Someone shares an ingredient as `[JEI:v1:item_stack;minecraft:stone] `. Everyone with JEI sees its
//! name there, and a click on it shows how it is made.
use crate::api::*;
use mod_api::text::{TextClick, TextHover, TextStyle};
use mod_api::{ClientHost, Text};

/// The command a click runs.
pub const COMMAND: &str = "jei_internal_show";
const VERSION: &str = "v1:";
const START: &str = "[JEI:";

/// `IngredientLink`: a kind of ingredient, and which one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    kind: String,
    uid: String,
}

/// `getIngredientUidString`.
fn uid(cx: &Context, ingredient: &TypedIngredient) -> String {
    // The data of an item can have brackets, which would end the link too early.
    let with = |id: String, data: &mod_api::Tag| format!("({id},{})", crate::snbt::write(data).replace('[', "(").replace(']', ")"));
    match cx.jei.ingredients().uid(cx.host, ingredient, UidContext::Ingredient) {
        Uid::Item(item) => item.id(cx.host).to_string(),
        Uid::ItemWith(item, data) => with(item.id(cx.host).to_string(), &data),
        Uid::Fluid(fluid) => fluid.id(cx.host).to_string(),
        Uid::FluidWith(fluid, data) => with(fluid.id(cx.host).to_string(), &data),
        Uid::Other(name) => name.to_string(),
    }
}

/// `createLinkMarker`: what stands in the chat for an ingredient.
pub fn marker(cx: &Context, ingredient: &TypedIngredient) -> String {
    let link = Link { kind: ingredient.ty().uid().into(), uid: uid(cx, ingredient) };
    format!("{START}{}] ", link.argument())
}

impl Link {
    fn argument(&self) -> String {
        format!("{VERSION}{};{}", self.kind, self.uid)
    }
    /// `parseCommandArgument`.
    pub fn read(text: &str) -> Option<Self> {
        let (kind, uid) = text.strip_prefix(VERSION)?.split_once(';')?;
        let right = !kind.is_empty() && !uid.is_empty() && !kind.contains(|c: char| c.is_whitespace() || "()=[]".contains(c));
        right.then(|| Self { kind: kind.into(), uid: uid.into() })
    }
    /// `parseShowRecipeCommand`: the link behind a command.
    pub fn of_command(command: &str) -> Option<Self> {
        Self::read(command.trim_start_matches('/').strip_prefix(COMMAND)?.strip_prefix(' ')?)
    }
    /// `resolveTypedIngredient`.
    pub fn find(&self, cx: &Context) -> Option<TypedIngredient> {
        let all = cx.jei.ingredients();
        let ty = all.types().into_iter().find(|ty| ty.uid() == self.kind)?;
        all.all(&ty).into_iter().find(|ingredient| uid(cx, ingredient) == self.uid)
    }
    /// `createLinkComponent`.
    fn shown(&self, cx: Option<&Context>) -> Text {
        let Some((cx, ingredient)) = cx.and_then(|cx| Some((cx, self.find(cx)?))) else { return Text::literal(format!("[{}]", self.uid)) };
        let name = cx.jei.ingredients().display_name(cx.host, &ingredient);
        let hover = ingredient.item().and_then(|stack| hover_item(cx.host, stack)).unwrap_or_else(|| TextHover::Text(Box::new(Text::literal(&name))));
        let mut style = TextStyle::default();
        style.color = Some("aqua".into());
        style.click = Some(TextClick::RunCommand(format!("{COMMAND} {}", self.argument())));
        style.hover = Some(hover);
        Text::literal(format!("[{name}]")).with_style(style)
    }
}

fn hover_item(host: &dyn ClientHost, stack: &mod_api::ItemStack) -> Option<TextHover> {
    let components = stack.components().map(|components| mod_api::Tag::Compound(components.as_nbt().clone()));
    Some(TextHover::Item { id: stack.item().id(host).to_string(), count: stack.count(), components })
}

/// `parseChatMessage`: the message with its links to click on. None when it has none.
pub fn with_links(cx: Option<&Context>, text: &str) -> Option<Text> {
    let mut result = Text::literal("");
    let mut any = false;
    let (mut from, mut search) = (0, 0);
    while let Some(start) = text[search..].find(START).map(|at| at + search) {
        let inside = start + START.len();
        let link = text[inside..].find(']').and_then(|end| Some((inside + end, Link::read(&text[inside..inside + end])?)));
        let Some((end, link)) = link else {
            search = inside;
            continue;
        };
        if start > from {
            result = result.append(Text::literal(&text[from..start]));
        }
        result = result.append(link.shown(cx));
        any = true;
        from = end + 1;
        search = from;
    }
    if from < text.len() {
        result = result.append(Text::literal(&text[from..]));
    }
    any.then_some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    #[test]
    fn a_shared_ingredient_becomes_a_link() {
        let jei = jei();
        jei.ingredients().add(&Context { host: &Player, jei: &jei }, vec![word("ore"), word("metal")]);
        let cx = &Context { host: &Player, jei: &jei };
        let marker = marker(cx, &word("ore"));
        assert_eq!(marker, "[JEI:v1:test;ore] ");
        let said = with_links(Some(cx), &format!("<Me> look: {marker}!")).unwrap();
        assert_eq!(said.plain(), "<Me> look: [ore] !");
        let Some(TextClick::RunCommand(command)) = &said.children[1].style.click else { panic!("no command") };
        assert_eq!(command, "jei_internal_show v1:test;ore");
        assert_eq!(read(&Link::of_command(command).unwrap().find(cx).unwrap()), "ore");
    }
    #[test]
    fn what_is_no_link_stays_as_it_is() {
        for text in ["hello", "[JEI:v2:test;ore]", "[JEI:v1:te st;ore]", "[JEI:v1:test;]", "[JEI:v1:test;ore"] {
            assert_eq!(with_links(None, text), None, "{text}");
        }
        let said = with_links(None, "[JEI:[JEI:v1:test;gone]").unwrap();
        assert_eq!(said.plain(), "[JEI:[gone]");
        assert!(said.children[1].style.click.is_none(), "nobody knows it");
    }
}
