//! The colours of Minecraft's dyes: `DyeColor` and `DyedItemColor`.
use crate::ingredients::component;
use mod_api::{ClientHost, ItemStack, Tag};

/// Name, colour on cloth, colour of a firework.
const DYES: [(&str, i32, i32); 16] = [
    ("white", 16_383_998, 15_790_320),
    ("orange", 16_351_261, 15_435_844),
    ("magenta", 13_061_821, 12_801_229),
    ("light_blue", 3_847_130, 6_719_955),
    ("yellow", 16_701_501, 14_602_026),
    ("lime", 8_439_583, 4_312_372),
    ("pink", 15_961_002, 14_188_952),
    ("gray", 4_673_362, 4_408_131),
    ("light_gray", 10_329_495, 11_250_603),
    ("cyan", 1_481_884, 2_651_799),
    ("purple", 8_991_416, 8_073_150),
    ("blue", 3_949_738, 2_437_522),
    ("brown", 8_606_770, 5_320_730),
    ("green", 6_192_150, 3_887_386),
    ("red", 11_546_150, 11_743_532),
    ("black", 1_908_001, 1_973_019),
];

/// Which dye it is. White when it says none, as in Minecraft.
pub fn of(host: &dyn ClientHost, stack: &ItemStack) -> usize {
    let Some(Tag::String(name)) = component(host, stack, "minecraft:dye") else { return 0 };
    DYES.iter().position(|dye| name.to_string_lossy() == dye.0).unwrap_or(0)
}
/// The colour that it gives a firework.
pub fn firework(host: &dyn ClientHost, stack: &ItemStack) -> i32 {
    DYES[of(host, stack)].2
}
/// The colour a thing has already.
pub fn worn(host: &dyn ClientHost, stack: &ItemStack) -> Option<i32> {
    match component(host, stack, "minecraft:dyed_color")? {
        Tag::Int(color) => Some(color),
        _ => None,
    }
}
/// `DyedItemColor.applyDyes`, for one dye.
pub fn mixed(worn: Option<i32>, dye: usize) -> i32 {
    let colors: Vec<[i32; 3]> = worn.into_iter().chain([DYES[dye].1]).map(|color| [color >> 16 & 255, color >> 8 & 255, color & 255]).collect();
    let count = colors.len() as i32;
    let strongest = |color: &[i32; 3]| color.iter().copied().max().unwrap_or(0);
    let strength: i32 = colors.iter().map(strongest).sum();
    let average = [0, 1, 2].map(|at| colors.iter().map(|color| color[at]).sum::<i32>() / count);
    let (wanted, now) = (strength as f32 / count as f32, strongest(&average) as f32);
    let [r, g, b] = average.map(|part| (part as f32 * wanted / now) as i32);
    r << 16 | g << 8 | b
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_dye_colors_a_thing_as_in_java() {
        assert_eq!(mixed(None, 14), 11_546_150);
        // Something red, then a blue dye: averages and the strength of both.
        assert_eq!(mixed(Some(0xFF_0000), 11), 0xD4_2E73);
    }
}
