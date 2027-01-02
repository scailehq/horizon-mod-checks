//! The names of mods, and how they look in a tooltip: `ModIdHelper` and `ModIdFormatConfig`.
use crate::api::{Context, IngredientType, TypedIngredient, colored};
use crate::config::Formatting;
use crate::text;
use mod_api::text::TextStyle;
use mod_api::{ClientHost, ItemResource, ItemStack, Text, TooltipElement};
use std::collections::{HashMap, HashSet};
use std::sync::{OnceLock, RwLock};

/// What stands for the name in a way of writing it.
const NAME: &str = "%MODNAME%";

/// `IModIdHelper`.
#[derive(Default)]
pub struct ModNames {
    format: RwLock<Vec<Formatting>>,
    /// How another mod already writes it below every item, when one does.
    other: OnceLock<Option<Text>>,
    aliases: RwLock<HashMap<String, HashSet<String>>>,
}

impl ModNames {
    pub(crate) fn set_format(&self, format: Vec<Formatting>) {
        *self.format.write().unwrap() = format;
    }
    /// No other mod writes names: a pretend game can't be asked.
    #[cfg(test)]
    pub fn hide_for_tests(&self) {
        let _ = self.other.set(None);
    }
    /// `addModAliases`: other names a mod is found by.
    pub fn add_aliases(&self, mod_id: &str, aliases: impl IntoIterator<Item = String>) {
        self.aliases.write().unwrap().entry(mod_id.to_owned()).or_default().extend(aliases);
    }
    /// `getModAliases`.
    pub fn aliases(&self, mod_id: &str) -> HashSet<String> {
        self.aliases.read().unwrap().get(mod_id).cloned().unwrap_or_default()
    }
    /// `getModNameForModId`: `Minecraft` for `minecraft`.
    pub fn name(&self, host: &dyn ClientHost, mod_id: &str) -> String {
        // A pretend game knows no mods.
        #[cfg(not(test))]
        if let mods = host.mods()
            && let name = mods.display_name(mod_id)
            && name != mod_id
        {
            return name.to_owned();
        }
        let _ = host;
        let mut letters = mod_id.chars();
        letters.next().map_or_else(String::new, |first| first.to_uppercase().chain(letters).collect())
    }

    /// Whether another mod writes the mod's name below every item: it is asked for an apple.
    fn other(&self, host: &dyn ClientHost) -> Option<&Text> {
        self.other
            .get_or_init(|| {
                let apple = ItemStack::of(crate::ingredients::item(host, "minecraft:apple")?);
                let lines = ItemResource::of(&apple).tooltip(host, false, false)?;
                lines.iter().skip(1).find_map(|line| match line {
                    TooltipElement::Text(line, color) => {
                        let [r, g, b, _] = color.to_le_bytes();
                        let line = if *color == u32::MAX || line.style.color.is_some() { line.clone() } else { colored(line.clone(), &format!("#{r:02X}{g:02X}{b:02X}")) };
                        text::replace_first(host, &line, "Minecraft", NAME)
                    }
                    TooltipElement::Image(_) => None,
                })
            })
            .as_ref()
    }
    /// `isDisplayingModNameEnabled`.
    pub fn shown(&self, host: &dyn ClientHost) -> bool {
        self.other(host).is_some() || !self.format.read().unwrap().is_empty()
    }
    /// `getFormattedModNameForModId`: the name as it looks in a tooltip.
    pub fn formatted(&self, host: &dyn ClientHost, mod_id: &str) -> Text {
        let name = plain(&self.name(host, mod_id));
        if let Some(format) = self.other(host) {
            return text::replace_first(host, format, NAME, &name).unwrap_or_else(|| format.clone().append(Text::literal(name)));
        }
        let style = self.format.read().unwrap().iter().fold(TextStyle::default(), |style, formatting| formatting.on(style));
        Text::literal(name).with_style(style)
    }
    /// `getModNameForTooltip`: none when it isn't shown, or another mod already shows it.
    pub fn for_tooltip(&self, cx: &Context, ingredient: &TypedIngredient) -> Option<Text> {
        if !self.shown(cx.host) || (self.other(cx.host).is_some() && ingredient.ty() == IngredientType::item()) {
            return None;
        }
        let helper = cx.jei.ingredients().helper(&ingredient.ty())?;
        Some(self.formatted(cx.host, &helper.display_mod_id(cx.host, ingredient)))
    }
}

/// `ChatFormatting.stripFormatting`.
fn plain(name: &str) -> String {
    let mut out = String::new();
    let mut chars = name.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '§' && chars.peek().is_some_and(|code| Formatting::of_code(*code).is_some()) {
            chars.next();
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn codes_are_left_out_of_names() {
        assert_eq!(super::plain("§9Some §lMod§ §z"), "Some Mod§ §z");
    }
}
