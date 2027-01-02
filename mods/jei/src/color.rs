//! The main colours of a picture, for searching by colour: `ColorGetter`, `ColorThief` and `MMCQ`.
use crate::config::ColorName;
use mod_api::{ClientHost, FluidStack, ItemKey, ItemStack, SpriteRef};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// `defaultColors`.
pub fn default_names() -> Vec<ColorName> {
    [
        ("White", 0xEEEEEE), ("LightBlue", 0x7492cc), ("Cyan", 0x00EEEE), ("Blue", 0x2222dd), ("LapisBlue", 0x25418b),
        ("Teal", 0x008080), ("Yellow", 0xcacb58), ("GoldenYellow", 0xEED700), ("Orange", 0xd97634), ("Pink", 0xD1899D),
        ("HotPink", 0xFC0FC0), ("Magenta", 0xb24bbb), ("Purple", 0x813eb9), ("EvilPurple", 0x2e1649), ("Lavender", 0xB57EDC),
        ("Indigo", 0x480082), ("Sand", 0xdbd3a0), ("Tan", 0xbb9b63), ("LightBrown", 0xA0522D), ("Brown", 0x634b33),
        ("DarkBrown", 0x3a2d13), ("LimeGreen", 0x43b239), ("SlimeGreen", 0x83cb73), ("Green", 0x008000), ("DarkGreen", 0x224d22),
        ("GrassGreen", 0x548049), ("Red", 0x963430), ("BrickRed", 0xb0604b), ("NetherBrick", 0x2a1516), ("Redstone", 0xce3e36),
        ("Black", 0x181515), ("CharcoalGray", 0x464646), ("IronGray", 0x646464), ("Gray", 0x808080), ("Silver", 0xC0C0C0),
    ]
    .map(|(name, color)| ColorName { name: name.into(), color })
    .into()
}

/// `slowPerceptualColorDistanceSquared`.
fn distance(a: u32, b: u32) -> f64 {
    let parts = |c: u32| [c >> 16 & 255, c >> 8 & 255, c & 255].map(|part| part as i32);
    let ([r1, g1, b1], [r2, g2, b2]) = (parts(a), parts(b));
    let mean = (r1 + r2) >> 1;
    let (r, g, b) = (r1 - r2, g1 - g2, b1 - b2);
    let squared = f64::from((((512 + mean) * r * r) >> 8) + 4 * g * g + (((767 - mean) * b * b) >> 8));
    let grey = |r: i32, g: i32, b: i32| {
        let grey = f64::from(r + g + b) / 3.0;
        (grey - f64::from(r)).abs() + (grey - f64::from(g)).abs() + (grey - f64::from(b)).abs()
    };
    let grey = grey(r1, g1, b1) - grey(r2, g2, b2);
    squared + grey * grey / 10.0
}

/// `getClosestColorName`.
pub fn closest_name(names: &[ColorName], color: u32) -> String {
    let default;
    let names = if names.is_empty() {
        default = default_names();
        &default
    } else {
        names
    };
    let mut best: Option<(f64, &ColorName)> = None;
    for name in names {
        let far = distance(name.color, color).abs();
        if best.is_none_or(|(least, _)| far < least) {
            best = Some((far, name));
        }
    }
    best.map(|(_, name)| name.name.clone()).unwrap_or_default()
}

/// A box of colours, five bits for each of red, green and blue.
#[derive(Clone, Debug)]
struct Cube {
    low: [usize; 3],
    high: [usize; 3],
    /// How many pixels are in it.
    count: i32,
}

fn index([r, g, b]: [usize; 3]) -> usize {
    (r << 10) + (g << 5) + b
}

impl Cube {
    fn cells(&self) -> impl Iterator<Item = [usize; 3]> + '_ {
        let [r, g, b] = [0, 1, 2].map(|i| self.low[i]..self.high[i] + 1);
        r.flat_map(move |r| {
            let b = b.clone();
            g.clone().flat_map(move |g| b.clone().map(move |b| [r, g, b]))
        })
    }
    fn new(low: [usize; 3], high: [usize; 3], histogram: &[i32]) -> Self {
        let mut cube = Self { low, high, count: 0 };
        cube.count = cube.cells().map(|cell| histogram[index(cell)]).sum();
        cube
    }
    fn volume(&self) -> i32 {
        (0..3).map(|i| (self.high[i] + 1 - self.low[i]) as i32).product()
    }
    fn average(&self, histogram: &[i32]) -> [i32; 3] {
        let (mut total, mut sums) = (0, [0i32; 3]);
        for cell in self.cells() {
            let count = histogram[index(cell)];
            total += count;
            for i in 0..3 {
                // Java adds a fraction to a whole number, and drops what is behind the point each time.
                sums[i] = (f64::from(sums[i]) + f64::from(count) * (cell[i] as f64 + 0.5) * 8.0) as i32;
            }
        }
        if total > 0 { sums.map(|sum| sum / total) } else { [0, 1, 2].map(|i| 8 * (self.low[i] + self.high[i] + 1) as i32 / 2) }
    }
    /// `medianCutApply`.
    fn cut(&self, histogram: &[i32]) -> Option<(Self, Option<Self>)> {
        match self.count {
            0 => return None,
            1 => return Some((self.clone(), None)),
            _ => {}
        }
        let wide = [0, 1, 2].map(|i| self.high[i] + 1 - self.low[i]);
        let most = wide.into_iter().max()?;
        let axis = wide.iter().position(|width| *width == most)?;
        let (from, to) = (self.low[axis], self.high[axis]);
        let mut sums = [-1i32; 32];
        let mut total = 0;
        for (i, sum) in sums.iter_mut().enumerate().take(to + 1).skip(from) {
            let (mut low, mut high) = (self.low, self.high);
            (low[axis], high[axis]) = (i, i);
            total += Self::new(low, high, histogram).count;
            *sum = total;
        }
        let middle = (from..=to).find(|i| sums[*i] > total / 2)?;
        let (left, right) = ((middle - from) as i32, (to - middle) as i32);
        let mut at = if left <= right { (to as i32 - 1).min(middle as i32 + right / 2) } else { (from as i32).max((f64::from(middle as i32 - 1) - f64::from(left) / 2.0) as i32) };
        while at < 0 || sums[at as usize] <= 0 {
            at += 1;
        }
        let mut at = at as usize;
        let ahead = |at: usize| if sums[at] == -1 { -1 } else { total - sums[at] };
        let mut rest = ahead(at);
        while rest == 0 && at > 0 && sums[at - 1] > 0 {
            at -= 1;
            rest = ahead(at);
        }
        let (mut high, mut low) = (self.high, self.low);
        high[axis] = at;
        low[axis] = at + 1;
        Some((Self::new(self.low, high, histogram), Some(Self::new(low, self.high, histogram))))
    }
}

/// `MMCQ.quantize` and the palette that comes from it.
fn palette(pixels: &[[u8; 3]], colors: usize) -> Vec<[i32; 3]> {
    if pixels.is_empty() || !(1..=256).contains(&colors) {
        return Vec::new();
    }
    let mut histogram = vec![0i32; 1 << 15];
    let (mut low, mut high) = ([31; 3], [0; 3]);
    for pixel in pixels {
        let cell = pixel.map(|part| usize::from(part >> 3));
        histogram[index(cell)] += 1;
        for i in 0..3 {
            low[i] = low[i].min(cell[i]);
            high[i] = high[i].max(cell[i]);
        }
    }
    let mut cubes = vec![Cube::new(low, high, &histogram)];
    let by_count = |a: &Cube, b: &Cube| a.count.wrapping_sub(b.count).cmp(&0);
    let by_both = |a: &Cube, b: &Cube| {
        let (ac, bc, av, bv) = (a.count, b.count, a.volume(), b.volume());
        if ac == bc { av.cmp(&bv) } else { ac.wrapping_mul(av).wrapping_sub(bc.wrapping_mul(bv)).cmp(&0) }
    };
    let go = |cubes: &mut Vec<Cube>, order: &dyn Fn(&Cube, &Cube) -> std::cmp::Ordering, target: i32| {
        let (mut found, mut tries) = (1, 0);
        while tries < 1000 {
            let Some(last) = cubes.last() else { return };
            if last.count == 0 {
                cubes.sort_by(order);
                tries += 1;
                continue;
            }
            let Some((one, two)) = last.cut(&histogram) else { return };
            cubes.pop();
            cubes.push(one);
            if let Some(two) = two {
                cubes.push(two);
                found += 1;
            }
            cubes.sort_by(order);
            if found >= target {
                return;
            }
            tries += 1;
        }
    };
    go(&mut cubes, &by_count, (0.75 * colors as f64).ceil() as i32);
    cubes.sort_by(by_both);
    let left = colors as i32 - cubes.len() as i32;
    go(&mut cubes, &by_both, left);
    let mut most = 0;
    let mut out = Vec::new();
    for cube in cubes.iter().rev() {
        let count = cube.count;
        if f64::from(count) >= f64::from(most) * 0.25 {
            out.push(cube.average(&histogram));
            most = count;
        }
    }
    out
}

/// `ColorGetter.getColors`: the main colours of `rgba`, times `tint`, as 0xFFRRGGBB.
fn main_colors(rgba: &[u8], tint: u32, count: usize) -> Vec<u32> {
    let all = rgba.as_chunks::<4>().0;
    let (mut pixels, mut i) = (Vec::new(), 0);
    while let Some([r, g, b, a]) = all.get(i) {
        if *a >= 125 {
            pixels.push([*r, *g, *b]);
            i += 2;
        } else {
            i += 1;
        }
    }
    let by = |part: i32, tint: u32| ((((part - 1) as f32 * tint as f32) / 255.0) as i32).clamp(0, 255) as u32;
    palette(&pixels, count).into_iter().map(|[r, g, b]| 0xFF00_0000 | by(r, tint >> 16 & 255) << 16 | by(g, tint >> 8 & 255) << 8 | by(b, tint & 255)).collect()
}

/// `BlockTintSource.color`: the colour of a plant when it stands nowhere.
fn tint(id: &str) -> u32 {
    match id.strip_prefix("minecraft:").unwrap_or_default() {
        "grass_block" | "short_grass" | "tall_grass" | "fern" | "large_fern" | "bush" => 0x7C_BD6B,
        "oak_leaves" | "jungle_leaves" | "acacia_leaves" | "dark_oak_leaves" | "mangrove_leaves" | "vine" => 0x48_B518,
        "spruce_leaves" => 0x61_9961,
        "birch_leaves" => 0x80_A755,
        "leaf_litter" => 0x5C_3C32,
        "lily_pad" => 0x71_C35C,
        _ => 0xFF_FFFF,
    }
}

/// The colours of every block's item, worked out once for each set of resource packs.
struct Known {
    version: u64,
    items: HashMap<ItemKey, Vec<u32>>,
    fluids: HashMap<String, Vec<u8>>,
}

static KNOWN: Mutex<Option<Arc<Known>>> = Mutex::new(None);

fn pixels(host: &dyn ClientHost, sprites: &[SpriteRef]) -> Vec<Option<Vec<u8>>> {
    let mut out = Vec::with_capacity(sprites.len());
    // The game gives 256 MB at once at most.
    for part in sprites.chunks(4096) {
        out.extend(host.sprite_pixels(part).unwrap_or_else(|_| vec![None; part.len()]));
    }
    out
}

fn known(host: &dyn ClientHost) -> Arc<Known> {
    let version = host.block_sprites_version();
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(known) = known.as_ref().filter(|known| known.version == version) {
        return known.clone();
    }
    let (mut items, mut states) = (Vec::new(), Vec::new());
    for item in host.item_keys() {
        if let Some(state) = host.item_block(item).and_then(|block| host.block_state_default(block)) {
            items.push(item);
            states.push(state);
        }
    }
    let (mut with, mut sprites) = (Vec::new(), Vec::new());
    for (item, looks) in items.into_iter().zip(host.block_sprites(&states)) {
        if let Some(sprite) = looks.and_then(|looks| looks.particle) {
            with.push(item);
            sprites.push(sprite);
        }
    }
    let colors = with.iter().zip(pixels(host, &sprites)).filter_map(|(item, pixels)| Some((*item, main_colors(&pixels?, tint(&item.id(host)), 2)))).collect();
    let fluids: Vec<_> = host
        .registry_entries("minecraft:fluid")
        .unwrap_or_default()
        .iter()
        .filter_map(|id| Some(host.fluid_look(&FluidStack::new(host.fluid_key(&id.to_string())?, 1000))?.sprite.to_string()))
        .collect();
    let names: Vec<_> = fluids.iter().map(String::as_str).collect();
    let (names, sprites): (Vec<_>, Vec<_>) = names.iter().zip(host.texture_sprites(&names)).filter_map(|(name, sprite)| Some(((*name).to_owned(), sprite?))).unzip();
    let fluids = names.into_iter().zip(pixels(host, &sprites)).filter_map(|(name, pixels)| Some((name, pixels?))).collect();
    let made = Arc::new(Known { version, items: colors, fluids });
    *known = Some(made.clone());
    made
}

/// The two main colours of a block's item. Other items have none, as in JEI.
pub fn of_item(host: &dyn ClientHost, stack: &ItemStack) -> Vec<u32> {
    known(host).items.get(&stack.item()).cloned().unwrap_or_default()
}

/// The main colour of a fluid.
pub fn of_fluid(host: &dyn ClientHost, stack: &FluidStack) -> Vec<u32> {
    let Some(look) = host.fluid_look(stack) else { return Vec::new() };
    known(host).fluids.get(&look.sprite.to_string()).map(|pixels| main_colors(pixels, look.tint, 1)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Made pictures, the same in Java: see `src/color_tests.txt`.
    fn picture(case: i64) -> (Vec<[u8; 3]>, usize) {
        let mut state = case;
        let mut next = |n: i64| {
            state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (state as u64 >> 33) as i64 % n
        };
        let n = 1 + next(if case % 3 == 0 { 8 } else { 128 });
        let base = 1 + next(6);
        let spread = 1 + next(if case % 2 == 0 { 256 } else { 40 });
        let bases: Vec<_> = (0..base).map(|_| [next(256), next(256), next(256)]).collect();
        let pixels = (0..n)
            .map(|_| {
                let base = bases[next(base) as usize];
                base.map(|part| (part + next(spread)).min(255) as u8)
            })
            .collect();
        (pixels, 1 + next(5) as usize)
    }

    /// The answers come from JEI's own `MMCQ.quantize`, run in Java.
    #[test]
    fn palettes_are_those_of_java() {
        for line in include_str!("color_tests.txt").lines() {
            let (case, expected) = line.split_once(':').unwrap();
            let (pixels, colors) = picture(case.parse().unwrap());
            let ours: String = palette(&pixels, colors).iter().map(|[r, g, b]| format!("{r},{g},{b};")).collect();
            assert_eq!(ours, expected, "picture {case}");
        }
    }

    #[test]
    fn a_picture_without_colours_has_none() {
        assert!(main_colors(&[0; 1024], 0xFF_FFFF, 2).is_empty());
    }

    #[test]
    fn colours_have_the_nearest_name() {
        assert_eq!(closest_name(&[], 0xFF96_3232), "Red");
        assert_eq!(closest_name(&[], 0x82_82_82), "Gray");
    }
}
