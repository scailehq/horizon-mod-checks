//! The colours of JEI's own words and boxes, which a resource pack can change: `JeiGuiColors`.
use mod_api::{ClientHost, Identifier, PackType};
use mod_api::serde_json::Value;
use std::sync::RwLock;

macro_rules! colors {
    ($($name:ident = $key:literal, $default:literal;)*) => {
        /// `GuiColor`.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[allow(missing_docs, dead_code, reason = "a resource pack may set one that JEI itself doesn't use")]
        pub enum GuiColor { $($name,)* }
        const KEYS: &[&str] = &[$($key,)*];
        const DEFAULTS: [u32; KEYS.len()] = [$($default,)*];
    };
}

colors! {
    TextWidget = "recipeTextWidgetText", 0xFF000000;
    ScrollBoxText = "recipeScrollBoxText", 0xFF000000;
    AnvilCost = "anvilExperienceCostText", 0xFF80FF20;
    AnvilCostError = "anvilExperienceCostErrorText", 0xFFFF6060;
    GrindstoneExperience = "grindstoneExperienceRewardText", 0xFF80FF20;
    BrewingSteps = "recipeBrewingStepsText", 0xFF808080;
    CompostingChance = "recipeCompostingChanceText", 0xFF808080;
    CookingExperience = "recipeCookingExperienceText", 0xFF808080;
    CookingTime = "recipeCookingTimeText", 0xFF808080;
    FuelSmeltCount = "recipeFuelSmeltCountText", 0xFF808080;
    TagInformation = "tagInformationText", 0xFF505050;
    TagInformationIdentifier = "tagInformationIdentifierText", 0xFFAAAAAA;
    CategoryIconText = "recipeCategoryIconText", 0xFFE0E0E0;
    CategoryTitle = "recipeCategoryTitleText", 0xFFFFFFFF;
    SearchText = "searchFieldText", 0xFFFFFFFF;
    SearchError = "searchFieldErrorText", 0xFFFF0000;
    HistoryLine = "lookupHistoryLine", 0xFF959595;
    PageNavigationBackground = "pageNavigationBackground", 0x30000000;
    PageNavigationText = "pageNavigationText", 0xFFFFFFFF;
    InteractiveTooltipDim = "interactiveIngredientTooltipScreenDim", 0x40000000;
    BookmarkedRecipe = "bookmarkedRecipeOverlay", 0x1100FF00;
    HiddenIngredient = "editModeHiddenIngredientOverlay", 0xDDFF0000;
    HiddenWildcard = "editModeHiddenWildcardOverlay", 0xDDFFA500;
    GhostTarget = "ghostIngredientDragTargetHighlight", 0x4013C90A;
    GhostHover = "ghostIngredientDragHoverHighlight", 0x804CC919;
    PageFlipHint = "bookmarkDragPageFlipHint", 0x4013C90A;
    PageFlipHighlight = "bookmarkDragPageFlipHighlight", 0x804CC919;
    TagContentCount = "tagContentTooltipCountText", 0xFFAAAAAA;
    RenderError = "ingredientRenderErrorText", 0xFFFF0000;
    TransferMissing = "recipeTransferMissingSlotHighlight", 0x66FF0000;
    TransferButton = "recipeTransferButtonHighlight", 0x80FFA500;
    DebugWidget = "debugWidgetArea", 0xAAAAAA00;
    DebugExclusion = "debugGuiExclusionArea", 0x44FF0000;
    DebugGui = "debugGuiArea", 0x22CCCC00;
    DebugRecipeIdeal = "debugRecipeGuiIdealArea", 0x4400FF00;
    DebugRecipeGui = "debugRecipeGuiArea", 0x44990044;
    DebugRecipeLayouts = "debugRecipeLayoutsArea", 0x44228844;
}

static NOW: RwLock<[u32; KEYS.len()]> = RwLock::new(DEFAULTS);

/// The colour as 0xAARRGGBB.
pub fn get(color: GuiColor) -> u32 {
    NOW.read().unwrap_or_else(|e| e.into_inner())[color as usize]
}

/// Reads them again from every resource pack, the lowest one first.
pub fn reload(host: &dyn ClientHost) {
    let mut colors = DEFAULTS;
    if let Ok(id) = Identifier::parse("jei:gui/colors.json") {
        for file in host.resource_stack(PackType::ClientResources, &id) {
            load(&file, &mut colors);
        }
    }
    *NOW.write().unwrap_or_else(|e| e.into_inner()) = colors;
}

fn load(file: &[u8], colors: &mut [u32; KEYS.len()]) {
    const FILE: &str = "jei:gui/colors.json";
    let json: Value = match mod_api::serde_json::from_slice(file) {
        Ok(json) => json,
        Err(error) => return crate::log::error(format_args!("Failed to load JEI GUI colors from resource: {FILE}: {error}")),
    };
    let Some(json) = json.as_object() else {
        return crate::log::error(format_args!("JEI GUI colors resource must be a JSON object: {FILE}"));
    };
    for (key, color) in KEYS.iter().zip(colors) {
        let Some(value) = json.get(*key) else { continue };
        match value.as_str().and_then(parse) {
            Some(read) => *color = read,
            None => crate::log::error(format_args!("Invalid JEI GUI color '{key}' in resource '{FILE}': {value}")),
        }
    }
}

/// `0xRRGGBB` or `0xAARRGGBB`.
fn parse(text: &str) -> Option<u32> {
    let text = text.trim();
    let digits = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X"))?;
    let digits = if digits.len() == 6 { format!("FF{digits}") } else { digits.to_owned() };
    if digits.len() != 8 || !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(&digits, 16).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pack_changes_some_colours() {
        let mut colors = DEFAULTS;
        load(br#"{"searchFieldText": "0x123456", "searchFieldErrorText": "0X80ABCDEF", "tagInformationText": "red", "other": 1}"#, &mut colors);
        assert_eq!(colors[GuiColor::SearchText as usize], 0xFF12_3456);
        assert_eq!(colors[GuiColor::SearchError as usize], 0x80AB_CDEF);
        assert_eq!(colors[GuiColor::TagInformation as usize], 0xFF50_5050);
        assert_eq!(parse("0x12345"), None);
    }
}
