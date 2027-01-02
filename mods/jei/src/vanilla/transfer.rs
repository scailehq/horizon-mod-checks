//! Filling Minecraft's own windows: what `VanillaPlugin` registers, and `PlayerRecipeTransferHandler`.
use super::cooking;
use crate::api::*;
use crate::transfer::Transfers;
use mod_api::{Identifier, Text};

/// `CookingRecipeTransferInfo`: the fuel is only put in when the recipe needs a certain one.
struct Cooking {
    menu: &'static str,
    page: Identifier,
}

impl TransferInfo for Cooking {
    fn menu(&self) -> MenuKind {
        MenuKind::of(self.menu)
    }
    fn recipe_type(&self) -> Identifier {
        self.page.clone()
    }
    fn recipe_slots(&self, cx: &Context, transfer: &Transfer) -> Vec<u32> {
        let specific = transfer.recipe::<GameRecipe>().is_some_and(|recipe| cooking::is_specific(&cooking::fuel(cx, &self.page, recipe)));
        if specific { vec![0, 1] } else { vec![0] }
    }
    fn inventory_slots(&self, _: &Context, _: &Transfer) -> Vec<u32> {
        (3..39).collect()
    }
}

/// The four places of the player's own inventory.
struct Player(InfoHandler<BasicTransfer>);

/// Which of the nine places of the page those are.
const PLACES: [usize; 4] = [0, 1, 3, 4];

impl TransferHandler for Player {
    fn menu(&self) -> MenuKind {
        MenuKind::Inventory
    }
    fn transfer(&self, cx: &Context, transfer: &Transfer, act: bool) -> TransferResult {
        if !has_server_support(cx) {
            return Err(user_error(Text::translate("jei.tooltip.error.recipe.transfer.no.server", vec![])));
        }
        let slots = transfer.slots_of(Role::Input);
        if slots.iter().enumerate().any(|(at, slot)| !PLACES.contains(&at) && !slot.is_empty()) {
            return Err(user_error(Text::translate("jei.tooltip.error.recipe.transfer.too.large.player.inventory", vec![])));
        }
        // A page without its nine places goes wrong in the original.
        let four: Option<Vec<_>> = PLACES.iter().map(|at| slots.get(*at).cloned()).collect();
        self.0.transfer(cx, &transfer.with_slots(four.ok_or_else(internal_error)?), act)
    }
}

pub fn register(transfers: &mut Transfers) {
    let page = super::page;
    let basic = |menu: &str, name: &str, first: u32, count: u32, inventory: u32| BasicTransfer {
        menu: MenuKind::of(&format!("minecraft:{menu}")),
        recipe_type: page(name),
        recipe: first..first + count,
        inventory: inventory..inventory + 36,
    };
    transfers.add_info(basic("crafting", "crafting", 1, 9, 10));
    transfers.add_info(basic("crafter_3x3", "crafting", 0, 9, 9));
    for (menu, name, block, fuel) in [
        ("minecraft:furnace", "smelting", "furnace", "smelting_fuel"),
        ("minecraft:smoker", "smoking", "smoker", "smoking_fuel"),
        ("minecraft:blast_furnace", "blasting", "blast_furnace", "blasting_fuel"),
    ] {
        transfers.add_info(Cooking { menu, page: page(name) });
        transfers.add_info(basic(block, fuel, 1, 1, 3));
    }
    transfers.add_info(basic("brewing_stand", "brewing", 0, 4, 5));
    transfers.add_info(basic("anvil", "anvil", 0, 2, 3));
    transfers.add_info(basic("smithing", "smithing", 0, 3, 4));
    let own = BasicTransfer { menu: MenuKind::Inventory, recipe_type: page("crafting"), recipe: 1..5, inventory: 9..45 };
    transfers.add(Player(InfoHandler(own)), page("crafting"));
}
