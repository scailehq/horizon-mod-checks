//! One page on the screen: the renderers of `client/render/page`.
use super::canvas::{Canvas, Rect, WHITE, holds};
use super::index::say;
use super::links;
use super::room::{Dressed, Room, chance, word};
use super::rows::painted;
use super::scholar::{self, Scholar, Spot};
use super::tip::{self, Tip};
use super::widget::{Press, Widget};
use super::words::{self, Block, in_book};
use crate::wrap;
use crate::engine::{self, Pose};
use crate::i18n;
use crate::looks;
use crate::viewer::Preview;
use crate::model::build::{as_title, entity_parts};
use crate::api::View;
use crate::model::page::{Drawn, ImageScale, ImageSize, Laid, Page, PageKind, RecipeKind, Shown, Slot};
use crate::model::{Book, Entry, Words};
use mod_api::text::TextStyle;
use mod_api::{ClientHost, Compound, FluidStack, GuiEntity, GuiEntityLook, GuiEntityView, ItemStack, Tag, Text};
use std::cell::{Cell, RefCell};
use std::sync::Arc;

pub const WIDE: i32 = 124;
pub const HIGH: i32 = 155;
const MIDDLE: i32 = WIDE / 2;
/// The frame around animals and structures.
const FRAME: Rect = [MIDDLE - 53, 7, 106, 106];
/// Where recipes begin.
const RECIPE: [i32; 2] = [MIDDLE - 49, 4];

/// Too small to be seen.
const SPECK: f32 = 1.0e-4;

/// An animal that stands on a page.
struct Mob {
    entity: GuiEntity,
    scale: f32,
    offset: f32,
    /// How big and how far down it is drawn. Only the game knows how big an animal is, once it draws it.
    fits: Cell<Option<[f32; 2]>>,
    pose: Pose,
}

/// `renderScale` and `renderOffset`, of an animal this wide and this high.
fn fitting([width, height]: [f32; 2], scale: f32, offset: f32) -> [f32; 2] {
    let most = width.max(height).max(1.0);
    [100.0 / most * 0.75 * scale, height.max(most) * 0.5 + offset]
}

/// One page, or a piece of a text that goes on from the page before.
pub struct Sheet {
    pub page: Arc<Page>,
    /// Where it lies on the book.
    pub at: [i32; 2],
    /// `BookSplitContinuationRenderer`.
    goes_on: bool,
    /// `setReservedBottomHeight`.
    reserved: i32,
    /// `pageSplitAllowed`.
    may_split: bool,
    /// Which one of the pictures.
    picture: usize,
    titles: [Option<Block>; 2],
    text: Block,
    /// `getTextY`.
    text_y: i32,
    mob: Option<Mob>,
    /// What a page about research was last called.
    called: Text,
    /// What a recipe viewer shows of both recipes, and where.
    previews: [Option<RefCell<Preview>>; 2],
    places: [Stands; 2],
    /// When the previews last heard that time goes by.
    ticked: Cell<u64>,
}

/// What a page needs to know of the screen that it is on.
pub struct Scene<'a> {
    pub on: &'a Dressed,
    pub entry: &'a Entry,
    pub scholar: &'a Scholar,
    /// Where the book lies.
    pub book: [i32; 2],
    /// `ticksInBook`: stands still with shift.
    pub ticks: i32,
}

/// `getRecipeHeight`.
fn recipe_height(kind: &Drawn) -> i32 {
    match kind {
        Drawn::There(page) => page.0.height(),
        Drawn::Here(RecipeKind::Crafting | RecipeKind::Smithing) => 75,
        _ => 45,
    }
}

/// `getImageBounds`.
fn picture_at(size: ImageSize) -> Rect {
    match size {
        ImageSize::Default => [12, 12, 100, 100],
        ImageSize::Wide => [12, 12, 100, 50],
        ImageSize::Small => [49, 12, 25, 25],
    }
}

/// `getFrameBounds`.
fn frame_of([x, y, width, height]: Rect) -> Rect {
    [x - 3, y - 3, width + 6, height + 6]
}

/// `has1` and `has2` of a page for a recipe viewer.
fn asks(slot: &Slot) -> bool {
    slot.recipe.is_some() || slot.attribute.asks()
}

/// What a page asks a recipe viewer for: `has1` and `has2` in `updateLayout`.
#[derive(Clone, Copy, Debug)]
struct Asked {
    titled: bool,
    scale: f32,
    /// How big the recipe is, if there is one.
    size: Option<[i32; 2]>,
}

/// `RecipeLayout`: where a recipe of a viewer and its title stand.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Stands {
    title: i32,
    rect: Rect,
    scale: f32,
}

/// `Math.round` of a `float`.
fn round(value: f32) -> i32 {
    (f64::from(value) + 0.5).floor() as i32
}

/// `updateLayout`: both recipes as big as the page wants, but never bigger than its place. Also how high all of it is.
fn viewer_places(asked: [Option<Asked>; 2], room: i32) -> ([Stands; 2], i32) {
    let mut scales = asked.map(|asked| match asked {
        Some(Asked { scale, size: Some([width, _]), .. }) if width > 0 => scale.max(0.0).min(WIDE as f32 / width as f32),
        Some(asked) => asked.scale.max(0.0),
        None => 0.0,
    });
    let gap = |at: usize| if at == 1 { 4 } else { 0 };
    let (mut fixed, mut recipes) = (0, 0.0);
    for (at, asked) in asked.iter().enumerate() {
        let Some(asked) = asked else { continue };
        fixed += gap(at) + if asked.titled { 12 } else { 0 };
        match asked.size {
            Some([_, height]) => recipes += f64::from(height as f32 * scales[at]),
            None => fixed += 40,
        }
    }
    let most = room - RECIPE[1];
    if f64::from(fixed) + recipes > f64::from(most) {
        let left = f64::from(most - fixed);
        let factor = if left <= 0.0 || recipes <= 0.0 { 0.0 } else { (left / recipes) as f32 };
        scales = scales.map(|scale| scale * factor);
    }
    let mut y = RECIPE[1];
    let mut places = [Stands::default(); 2];
    for (at, asked) in asked.iter().enumerate() {
        let Some(asked) = asked else { continue };
        y += gap(at);
        let (title, scale) = (y, scales[at]);
        y += if asked.titled { 12 } else { 0 };
        let mut rect = [0, y, 0, 0];
        match asked.size {
            Some(size) if scale > 0.0 => {
                let [width, height] = size.map(|side| round(side as f32 * scale).max(1));
                rect = [(WIDE - width) / 2, y, width, height];
                y += height;
            }
            Some(_) => {}
            None => y += 40,
        }
        places[at] = Stands { title, rect, scale };
    }
    (places, (y - RECIPE[1]).min(most))
}

/// `describeQuery`, or the name of the recipe.
fn described(host: &dyn ClientHost, slot: &Slot) -> String {
    if let Some(recipe) = &slot.recipe {
        return recipe.clone();
    }
    let asked = &slot.attribute;
    let all = [("input", &asked.input), ("output", &asked.output), ("workstation", &asked.workstation)];
    let all = all.into_iter().flat_map(|(name, stacks)| {
        stacks.iter().map(move |stack| format!("{name}={}", stack.item().id(host)))
    });
    all.collect::<Vec<_>>().join(", ")
}

/// `getTextY`. `viewed` is how high the recipes of a viewer are; before the page is shown, they have no height yet.
fn text_y(host: &dyn ClientHost, page: &Page, titled: bool, viewed: Option<i32>) -> i32 {
    match &page.kind {
        PageKind::Text { separator: true, .. } | PageKind::Scholarship { .. } if titled => 17,
        PageKind::Text { .. } if titled => 7,
        PageKind::Text { .. } | PageKind::Scholarship { .. } | PageKind::Empty => -4,
        PageKind::Entity { .. } | PageKind::Multiblock { .. } => 115,
        PageKind::Spotlight { .. } => 40,
        PageKind::Image { size, .. } => {
            let [_, y, _, height] = frame_of(picture_at(*size));
            y + height + 2
        }
        PageKind::Recipe { kind: Drawn::Here(RecipeKind::Viewer), .. } => RECIPE[1] + viewed.unwrap_or(0),
        PageKind::Recipe { kind, second_title, slots, .. } => {
            let second = slots[1].shown.is_some();
            let recipes = recipe_height(kind) * if second { 2 } else { 1 };
            let untitled = second_title.is_empty(&|text| say(host, text));
            RECIPE[1] + recipes - if untitled { 10 } else { 0 } - if second { 10 } else { 0 }
        }
    }
}

/// `getBookTextHolderBounds` of the text.
fn bounds(book: &Book, text_y: i32, reserved: i32) -> Rect {
    in_book(&book.theme, [0, text_y, WIDE, HIGH - reserved - text_y])
}

fn is_titled(host: &dyn ClientHost, page: &Page) -> bool {
    !page.title.is_empty(&|text| say(host, text))
}

/// `splitForPage`: the lines of a page, and those of the pages that its text goes on.
fn split(host: &dyn ClientHost, book: &Book, words: &Words, [_, _, width, height]: Rect) -> Vec<Vec<Text>> {
    let lines = match words.is_empty(&|text| say(host, text)) {
        true => Vec::new(),
        false => Block::full(host, words, 0, 0, width).lines,
    };
    words::pieces(lines, height, words::continuation(book)[3])
}

/// The pieces of a page's text that need pages of their own.
pub fn others(host: &dyn ClientHost, book: &Book, page: &Page, reserved: i32) -> Vec<Vec<Text>> {
    if !page.splits(book) {
        return Vec::new();
    }
    let text_y = text_y(host, page, is_titled(host, page), None);
    split(host, book, &page.text, bounds(book, text_y, reserved)).split_off(1)
}

/// `loadEntity`.
fn mob(host: &dyn ClientHost, entity: &str, scale: f32, offset: f32) -> Option<Mob> {
    let (kind, data) = entity_parts(entity);
    let kind = crate::ids::parse(kind).ok()?;
    host.entity_type_dimensions(&kind)?;
    let data = if data.is_empty() { Compound::new() } else { compound(host, &data).unwrap_or_default() };
    let pose = stands(&data, chance(host));
    let entity = GuiEntity::with_data(kind, data);
    Some(Mob { entity, scale, offset, fits: Cell::new(None), pose })
}

/// A new animal looks to some side, `random` being from 0 to 1, and one with data of its own to where that says. The
/// original draws ten ticks later than now, so every turn since the animal was made counts ten times.
fn stands(data: &Compound, random: f32) -> Pose {
    let ten = |to: f32| (to + 180.0).rem_euclid(360.0) * 10.0 - 1800.0;
    if data.is_empty() {
        return Pose { head: ten(random * std::f32::consts::TAU), ..Pose::default() };
    }
    let turn = match data.get(&"Rotation".into()) {
        Some(Tag::List(list)) => std::array::from_fn(|at| match list.get(at) {
            Some(Tag::Float(bits)) => f32::from_bits(*bits),
            _ => 0.0,
        }),
        _ => [0.0; 2],
    };
    Pose { body: ten(turn[0]), head: ten(turn[0]), pitch: turn[1].clamp(-90.0, 90.0) }
}

/// `TagParser.parseCompoundFully`. The game reads such words as a part of an item.
fn compound(host: &dyn ClientHost, words: &str) -> Option<Compound> {
    const DATA: &str = "minecraft:custom_data";
    let item = format!("{{id:\"minecraft:stone\",count:1,components:{{\"{DATA}\":{words}}}}}");
    let saved = host.item_from_snbt(&item)?.to_nbt(host)?;
    let mut data = match saved.get(&"components".into())?.get(DATA)? {
        Tag::Compound(data) => data.clone(),
        _ => return None,
    };
    // The game gives it its own.
    for name in ["id", "Pos", "UUID"] {
        data.remove(&name.into());
    }
    Some(data)
}

/// `PlaceRecipeHelper.placeRecipe` in a field of three by three: a single line or column stands in the middle.
fn places(width: usize, height: usize) -> impl Iterator<Item = [i32; 2]> {
    let nudge = |size: usize| if size == 1 { 1 } else { 0 };
    let all = (0..height.min(3)).flat_map(move |y| (0..width.min(3)).map(move |x| [x, y]));
    all.map(move |[x, y]| [x as i32 + nudge(width), y as i32 + nudge(height)])
}

/// `isMouseInRange`.
fn in_range(mouse: [i32; 2], [x, y, width, height]: Rect) -> bool {
    mouse[0] > x && mouse[1] > y && mouse[0] <= x + width && mouse[1] <= y + height
}

/// What a page of another mod knows of a recipe.
fn view(shown: &Shown) -> Option<View> {
    let Laid::Own(data) = &shown.laid else { return None };
    Some(View { result: shown.result.clone(), data: data.0.clone() })
}

/// What is drawn on one page.
pub struct Pen<'a, 'b, 'c> {
    canvas: &'a mut Canvas<'b>,
    room: &'a Room<'c>,
    scene: &'a Scene<'a>,
    /// On the page, and on the window.
    mouse: [i32; 2],
    pointer: [i32; 2],
    titles: [Option<Block>; 2],
}

/// For the pages of other mods. Places are on the page, whose left top corner is 0, 0.
impl Pen<'_, '_, '_> {
    pub fn host(&self) -> &dyn ClientHost {
        self.canvas.host
    }

    pub fn mouse(&self) -> [i32; 2] {
        self.mouse
    }

    /// `isMouseInRange`. The place is `[x, y, width, height]`.
    pub fn is_over(&self, place: Rect) -> bool {
        in_range(self.mouse, place)
    }

    /// `getTicksInBook`.
    pub fn ticks(&self) -> i32 {
        self.scene.ticks
    }

    /// `renderTitle`, if there is one. The original puts its middle at [`PAGE_WIDTH`](crate::api::PAGE_WIDTH) / 2.
    pub fn title(&mut self, second: bool, x: i32, y: i32) {
        if let Some(title) = self.titles[usize::from(second)].take() {
            self.moved([(x - MIDDLE) as f32, y as f32], 1.0, |pen| title.draw(pen.canvas, WHITE));
            self.titles[usize::from(second)] = Some(title);
        }
    }

    pub fn has_title(&self, second: bool) -> bool {
        self.titles[usize::from(second)].is_some()
    }

    /// A picture of the book's theme.
    pub fn art(&mut self, art: looks::Art, x: i32, y: i32) {
        self.canvas.sprite(&self.scene.on.looks.get(art), x, y);
    }

    /// `blitSprite`: a picture from `textures/gui/sprites/`.
    pub fn sprite(&mut self, id: &str, place: Rect) {
        self.canvas.sprite_named(id, place, WHITE);
    }

    /// `blit`: the part of a file that begins at `from`. The whole file counts as `whole` big.
    pub fn picture(&mut self, file: &str, place: Rect, from: [i32; 2], whole: [i32; 2]) {
        self.canvas.picture_part(file, place, from, [place[2], place[3]], whole);
    }

    /// `renderItemStacks`: one after the other, each for a second. The one under the mouse tells what it is.
    pub fn items(&mut self, x: i32, y: i32, stacks: &[ItemStack]) {
        let now = (self.scene.ticks / 20) as usize % stacks.len().max(1);
        let Some(stack) = stacks.get(now) else { return };
        self.canvas.item_told(stack, x, y, None);
        if in_range(self.mouse, [x, y, 16, 16]) {
            self.tell_item(stack);
        }
    }

    /// `setTooltipStack`: a click then shows its recipes.
    fn tell_item(&mut self, stack: &ItemStack) {
        let lines = links::item_lines(self.room, stack, false);
        let tip = tip::gathered(self.canvas, lines, self.pointer);
        self.canvas.hint_item(tip, stack.clone());
    }

    /// `renderFluidStacks`, 18 dots wide and as high as it is full. `capacity` is usually 1000.
    pub fn fluids(&mut self, x: i32, y: i32, stacks: &[FluidStack], capacity: u32) {
        const SIDE: i32 = 18;
        const TILE: i32 = 16;
        let there: Vec<&FluidStack> = stacks.iter().filter(|stack| stack.amount > 0).collect();
        let Some(stack) = there.get((self.scene.ticks / 20) as usize % there.len().max(1)) else { return };
        let host = self.canvas.host;
        if let Some(look) = host.fluid_look(stack).filter(|_| capacity > 0) {
            let high = (i64::from(stack.amount) * i64::from(SIDE) / i64::from(capacity)).clamp(1, i64::from(SIDE)) as i32;
            let top = y + SIDE - high;
            self.canvas.clip(x, top, x + SIDE, y + SIDE);
            for (across, down) in [(0, 0), (TILE, 0), (0, TILE), (TILE, TILE)] {
                self.canvas.block_sprite(&look.sprite, [x + across, top + down, TILE, TILE], look.tint);
            }
            self.canvas.unclip();
        }
        if in_range(self.mouse, [x, y, SIDE, SIDE]) {
            let id = stack.key().map(|fluid| fluid.id(host).to_string()).unwrap_or_default();
            let mut lines = vec![Text::literal(host.fluid_name(&id))];
            if host.gui_options().advanced_item_tooltips {
                lines.push(painted(Text::literal(id), "dark_gray"));
            }
            let amounts = [stack.amount, 1000].map(|amount| Text::literal(amount.to_string())).to_vec();
            lines.push(painted(Text::translate(i18n::FLUID_AMOUNT_AND_CAPACITY, amounts), "gray"));
            self.canvas.hint(Tip::new(lines, self.pointer));
        }
    }

    /// `setTooltip`: stands beside the mouse.
    pub fn tooltip(&mut self, lines: Vec<Text>) {
        self.canvas.hint(Tip::new(lines, self.pointer));
    }

    pub fn width(&self, text: &Text) -> i32 {
        self.canvas.width(text)
    }

    /// `color` begins with how much of it is seen, such as `0xFF00_0000`.
    pub fn text(&mut self, text: &Text, x: i32, y: i32, color: u32, shadow: bool) {
        self.canvas.text(text, x, y, color, shadow);
    }

    /// `pose()`: everything that `draw` draws is moved, and then this many times as big.
    pub fn moved(&mut self, [x, y]: [f32; 2], times: f32, draw: impl FnOnce(&mut Self)) {
        self.canvas.push();
        self.canvas.shift(x, y);
        self.canvas.scale(times);
        draw(self);
        self.canvas.pop();
    }
}

impl Pen<'_, '_, '_> {
    /// `drawWrappedStringNoShadow`.
    fn warning(&mut self, text: Text, y: i32) {
        let lines = wrap::split(self.canvas.host, &painted(text, "red"), WIDE);
        Block::plain(lines, 0, y + words::LINE).draw(self.canvas, WHITE);
    }

    fn recipe(&mut self, kind: RecipeKind, recipe: &Shown, y: i32, titles: [i32; 2], title: Option<&Block>) {
        let looks = &self.scene.on.looks;
        let x = RECIPE[0];
        if let Some(title) = title {
            self.canvas.push();
            self.canvas.shift(0.0, titles[0] as f32);
            title.draw(self.canvas, WHITE);
            self.canvas.pop();
        }
        let y = y + titles[1];
        match &recipe.laid {
            Laid::Shaped { .. } | Laid::Shapeless(_) if kind == RecipeKind::Crafting => {
                self.canvas.sprite(&looks.get(looks::CRAFTING), x - 2, y - 2);
                if matches!(recipe.laid, Laid::Shapeless(_)) {
                    let at = [x + 62, y + 2];
                    self.canvas.sprite(&looks.get(looks::SHAPELESS), at[0], at[1]);
                    if in_range(self.mouse, [at[0], at[1], 11, 11]) {
                        self.canvas.hint(Tip::new(vec![word(i18n::RECIPE_CRAFTING_SHAPELESS)], self.pointer));
                    }
                }
                self.items(x + 79, y + 22, &recipe.result);
                match &recipe.laid {
                    Laid::Shaped { width, height, slots } => {
                        for ([across, down], slot) in places(*width, *height).zip(slots) {
                            self.items(x + across * 19 + 3, y + down * 19 + 3, slot.as_deref().unwrap_or_default());
                        }
                    }
                    Laid::Shapeless(slots) => {
                        for ([across, down], slot) in places(3, 3).zip(slots) {
                            self.items(x + across * 19 + 3, y + down * 19 + 3, slot);
                        }
                    }
                    _ => {}
                }
                self.items(x + 79, y + 41, &recipe.station);
            }
            Laid::Smithing(slots) => {
                self.canvas.sprite(&looks.get(looks::SMITHING), x, y - 2);
                for (slot, down) in slots.iter().zip([2, 21, 40]) {
                    self.items(x + 4, y + down, slot);
                }
                self.items(x + 40, y + 21, &recipe.station);
                self.items(x + 76, y + 21, &recipe.result);
            }
            Laid::One(slot) => {
                self.canvas.sprite(&looks.get(looks::PROCESSING), x, y);
                self.items(x + 4, y + 4, slot);
                self.items(x + 40, y + 4, &recipe.station);
                self.items(x + 76, y + 4, &recipe.result);
            }
            _ => {}
        }
    }
}

impl Sheet {
    /// `onBeginDisplayPage`.
    pub fn new(room: &Room<'_>, scene: &Scene<'_>, page: Arc<Page>, at: [i32; 2], reserved: i32, may_split: bool) -> Sheet {
        let mut sheet = Sheet {
            at,
            goes_on: false,
            reserved,
            may_split,
            picture: 0,
            titles: [None, None],
            text: Block::default(),
            text_y: 0,
            mob: None,
            called: Text::default(),
            previews: [None, None],
            places: Default::default(),
            ticked: Cell::new(0),
            page,
        };
        match &sheet.page.kind {
            PageKind::Entity { entity, scale, offset, .. } => {
                sheet.mob = mob(room.host, entity, *scale, *offset);
                if sheet.mob.is_none() {
                    crate::log::error(&format!("Failed to load entity {entity}"));
                }
            }
            PageKind::Scholarship { stage } => {
                sheet.reserved = scene.scholar.most(room, scene.entry, stage.as_deref());
            }
            PageKind::Recipe { kind: Drawn::Here(RecipeKind::Viewer), slots, .. } => {
                let find = |slot: &Slot| Preview::find(room.host, slot).map(RefCell::new);
                sheet.previews = [0, 1].map(|at| asks(&slots[at]).then(|| find(&slots[at])).flatten());
            }
            _ => {}
        }
        sheet.write(room, scene);
        sheet
    }

    /// A page with what was left of a text.
    pub fn more(on: &Dressed, page: Arc<Page>, at: [i32; 2], lines: Vec<Text>) -> Sheet {
        let [x, y, ..] = words::continuation(&on.book);
        Sheet {
            page,
            at,
            goes_on: true,
            reserved: 0,
            may_split: true,
            picture: 0,
            titles: [None, None],
            text: Block::plain(lines, x, y),
            text_y: y,
            mob: None,
            called: Text::default(),
            previews: [None, None],
            places: Default::default(),
            ticked: Cell::new(0),
        }
    }

    /// Lays the texts out.
    fn write(&mut self, room: &Room<'_>, scene: &Scene<'_>) {
        let (host, book) = (room.host, &scene.on.book);
        let font = room.font(&book.font);
        let page = self.page.clone();
        let empty = |words: &Words| words.is_empty(&|text| say(host, text));
        let line = |words: &Words, y: i32| (!empty(words)).then(|| Block::title(host, words, &font, MIDDLE, y));
        self.titles = match &page.kind {
            PageKind::Recipe { second_title, .. } => [line(&page.title, 0), line(second_title, 0)],
            PageKind::Scholarship { stage } if empty(&page.title) => {
                let title = scene.scholar.block(room, scene.entry, stage.as_deref()).title.clone();
                self.called = title.clone();
                let mut whole = Text::literal("");
                whole.children.push(title);
                [line(&Words::Ready(as_title(whole, book.theme.title_color)), 0), None]
            }
            _ => [line(&page.title, 0), None],
        };
        let viewed = self.place_recipes();
        self.text_y = text_y(host, &page, self.titles[0].is_some(), Some(viewed));
        self.text = match empty(&page.text) {
            true => Block::default(),
            false => self.lines(host, book, &page),
        };
    }

    /// Finds the places for the recipes of a viewer, and says how high they are.
    fn place_recipes(&mut self) -> i32 {
        let PageKind::Recipe { slots, .. } = &self.page.kind else { return 0 };
        let asked = [0, 1].map(|at| {
            asks(&slots[at]).then(|| Asked {
                titled: self.titles[at].is_some(),
                scale: slots[at].attribute.scale,
                size: self.previews[at].as_ref().map(|preview| preview.borrow().size()),
            })
        });
        let (places, high) = viewer_places(asked, HIGH - self.reserved);
        self.places = places;
        high
    }

    /// The recipes of a viewer that can be seen, with their places.
    fn seen(&self) -> impl Iterator<Item = (&RefCell<Preview>, &Stands)> {
        let all = self.previews.iter().zip(&self.places);
        all.filter_map(|(preview, place)| Some((preview.as_ref()?, place))).filter(|(_, place)| place.scale > 0.0)
    }

    /// `mouseClickedIngredient`: something in a recipe of a viewer that isn't an item. `mouse` is on the page.
    pub fn click_recipe(&self, host: &dyn ClientHost, mouse: [f32; 2], uses: bool) -> bool {
        self.seen().any(|(preview, place)| {
            let on = [0, 1].map(|axis| mouse[axis] as i32 - place.rect[axis]);
            holds(place.rect, mouse) && preview.borrow_mut().click(host, on, place.scale, uses)
        })
    }

    /// `renderBookTextHolder`: cut off where the next page goes on, or as long as it is, or made smaller.
    fn lines(&self, host: &dyn ClientHost, book: &Book, page: &Page) -> Block {
        let rect = bounds(book, self.text_y, self.reserved);
        let splits = page.splits(book);
        if splits && self.may_split {
            return Block::plain(split(host, book, &page.text, rect).swap_remove(0), rect[0], rect[1]);
        }
        if !page.scales(book) && !splits {
            return Block::full(host, &page.text, rect[0], rect[1], rect[2]);
        }
        Block::fitting(host, &page.text, rect)
    }

    /// Its buttons. `number` says which page it is on the screen.
    pub fn widgets(&self, book: [i32; 2], number: usize) -> Vec<Widget> {
        let place = |x, y, width| [x + book[0] + self.at[0], y + book[1] + self.at[1], width, 7];
        match &self.page.kind {
            _ if self.goes_on => Vec::new(),
            PageKind::Image { size, .. } => {
                let [x, y, width, height] = picture_at(*size);
                let [left, top, wide, high] = frame_of([x, y, width, height]);
                let at = match size {
                    ImageSize::Small => [[x - 10, y + height - 7], [x + width + 5, y + height - 7]],
                    _ => [[left + wide - 21, top + high - 12], [left + wide - 11, top + high - 12]],
                };
                let arrow = |forward: bool, art, name: &str| {
                    let [x, y] = at[usize::from(forward)];
                    Widget::simple(Press::Picture { sheet: number, forward }, place(x, y, 5), art, name, name)
                };
                vec![
                    arrow(false, looks::SMALL_PREVIOUS_PAGE, i18n::BUTTON_PREVIOUS),
                    arrow(true, looks::SMALL_NEXT_PAGE, i18n::BUTTON_NEXT),
                ]
            }
            PageKind::Multiblock { button: true, .. } => {
                let press = |layers| Press::Preview { sheet: number, layers };
                let (name, tip) = (i18n::BUTTON_VISUALIZE, i18n::BUTTON_VISUALIZE_TOOLTIP);
                let all = Widget::simple(press(false), place(13, 102, 11), looks::VISUALIZE, name, tip);
                let (name, tip) = (i18n::BUTTON_VISUALIZE_LAYERS, i18n::BUTTON_VISUALIZE_LAYERS_TOOLTIP);
                vec![all, Widget::simple(press(true), place(26, 102, 11), looks::VISUALIZE_LAYERS, name, tip)]
            }
            _ => Vec::new(),
        }
    }

    /// Whether there is another picture that way.
    pub fn can_turn(&self, forward: bool) -> bool {
        match &self.page.kind {
            PageKind::Image { pictures, .. } if forward => self.picture + 1 < pictures.len(),
            PageKind::Image { .. } => self.picture > 0,
            _ => false,
        }
    }

    pub fn turn(&mut self, forward: bool) {
        if self.can_turn(forward) {
            self.picture = if forward { self.picture + 1 } else { self.picture - 1 };
        }
    }

    /// `getClickedComponentStyleAt`. `mouse` is on the page.
    pub fn hit(&self, host: &dyn ClientHost, mouse: [f32; 2]) -> Option<TextStyle> {
        if mouse[0] <= 0.0 || mouse[1] <= 0.0 {
            return None;
        }
        let title = match self.page.kind {
            PageKind::Recipe { .. } => None,
            _ => self.titles[0].as_ref(),
        };
        let text = title.and_then(|title| title.hit(host, mouse)).or_else(|| self.text.hit(host, mouse));
        text.or_else(|| match &self.page.kind {
            PageKind::Recipe { kind: Drawn::There(page), slots, .. } if !self.goes_on => {
                page.0.style_at(host, &view(slots[0].shown.as_ref()?)?, mouse)
            }
            _ => None,
        })
    }

    /// Where a place on the window is on this page.
    pub fn local(&self, book: [i32; 2], mouse: [f32; 2]) -> [f32; 2] {
        [0, 1].map(|axis| mouse[axis] - (book[axis] + self.at[axis]) as f32)
    }

    /// `mouseClicked`: only research has something to click that isn't a button or a text.
    pub fn research(&self, room: &Room<'_>, entry: &Entry, scholar: &Scholar) -> Option<(Arc<super::rows::Block>, Spot)> {
        let PageKind::Scholarship { stage } = &self.page.kind else { return None };
        let block = scholar.block(room, entry, stage.as_deref());
        let top = scholar::top(&block, 0);
        (!block.is_empty()).then_some((block, Spot { x: 0, top }))
    }

    /// `renderPage`.
    pub fn draw(&mut self, canvas: &mut Canvas<'_>, room: &Room<'_>, scene: &Scene<'_>, pointer: [i32; 2]) {
        if let PageKind::Scholarship { stage } = &self.page.kind
            && scene.scholar.block(room, scene.entry, stage.as_deref()).title != self.called
        {
            // What has to be done is something else now.
            self.write(room, scene);
        }
        let [x, y] = self.at;
        canvas.push();
        canvas.shift(x as f32, y as f32);
        let mouse = [0, 1].map(|axis| pointer[axis] - scene.book[axis] - self.at[axis]);
        self.contents(&mut Pen { canvas, room, scene, mouse, pointer, titles: [None, None] });
        let color = scene.on.book.theme.text_color;
        if self.goes_on || !self.is_over_text() {
            self.text.draw(canvas, color);
        }
        if let Some(style) = self.hit(room.host, mouse.map(|side| side as f32)) {
            links::hover(canvas, room, &scene.on.book, Some(&scene.entry.id), &style, pointer);
        }
        for (preview, place) in self.seen().filter(|(_, place)| holds(place.rect, mouse.map(|side| side as f32))) {
            let on = [0, 1].map(|axis| mouse[axis] - place.rect[axis]);
            preview.borrow_mut().tell(room.host, on, place.scale, pointer);
        }
        if *room.debug {
            self.debug(canvas, &scene.on.book);
        }
        canvas.pop();
    }

    /// Whether something is drawn after the text, so that it lies over it when it is too long.
    fn is_over_text(&self) -> bool {
        use PageKind::{Entity, Image, Scholarship, Spotlight};
        matches!(self.page.kind, Entity { .. } | Image { .. } | Spotlight { .. } | Scholarship { .. })
    }

    fn contents(&self, pen: &mut Pen<'_, '_, '_>) {
        if self.goes_on {
            return;
        }
        let looks = &pen.scene.on.looks;
        let (title, color) = (self.titles[0].as_ref(), pen.scene.on.book.theme.text_color);
        let is_recipe = matches!(self.page.kind, PageKind::Recipe { .. });
        if let PageKind::Multiblock { .. } = self.page.kind {
            pen.canvas.sprite(&looks.get(looks::MEDIA_FRAME), FRAME[0], FRAME[1]);
        }
        if let Some(title) = title.filter(|_| !is_recipe) {
            title.draw(pen.canvas, WHITE);
        }
        if self.is_over_text() {
            let separated = matches!(self.page.kind, PageKind::Scholarship { .. }) && title.is_some();
            if separated {
                pen.scene.on.separator(pen.canvas, MIDDLE, 12);
            }
            self.text.draw(pen.canvas, color);
        }
        match &self.page.kind {
            PageKind::Text { separator: true, .. } if title.is_some() => {
                pen.scene.on.separator(pen.canvas, MIDDLE, 12);
            }
            PageKind::Multiblock { multiblock, .. } => {
                if let Some(shown) = pen.room.shelf.multiblocks.get(multiblock) {
                    super::stage::draw(pen.canvas, pen.room, shown, [FRAME[0], FRAME[1]], FRAME[2], pen.scene.ticks);
                }
            }
            PageKind::Text { .. } | PageKind::Empty => {}
            PageKind::Entity { rotate, rotation, .. } => {
                pen.canvas.sprite(&looks.get(looks::MEDIA_FRAME), FRAME[0], FRAME[1]);
                let turned = if *rotate { pen.room.clock.total() } else { *rotation };
                self.animal(pen, turned);
            }
            PageKind::Image { pictures, border, legacy, size, scale } => {
                let at @ [x, y, width, height] = picture_at(*size);
                let frame = frame_of(at);
                let double = [width * 2, height * 2];
                if let Some(picture) = pictures.get(self.picture) {
                    let place = match scale {
                        ImageScale::Fit => at,
                        ImageScale::Actual => [x, y, double[0], double[1]],
                    };
                    let whole = if *legacy && *scale == ImageScale::Fit { [256; 2] } else { double };
                    pen.canvas.picture(picture, place, [0.0; 2], double, whole);
                }
                if *border {
                    pen.canvas.sprite_in(&looks.get(looks::MEDIA_FRAME), frame);
                }
                if pictures.len() > 1 && *border && *size != ImageSize::Small {
                    let [x, y] = [frame[0] + frame[2] - 23, frame[1] + frame[3] - 15];
                    pen.canvas.fill(x, y, x + 20, y + 11, 0x4400_0000);
                    pen.canvas.fill(x - 1, y - 1, x + 20, y + 11, 0x4400_0000);
                }
            }
            PageKind::Spotlight { item } => {
                pen.canvas.sprite(&looks.get(looks::SPOTLIGHT), MIDDLE - 33, 10);
                pen.items(MIDDLE - 8, 15, item.stacks());
            }
            PageKind::Scholarship { stage } => {
                let block = pen.scene.scholar.block(pen.room, pen.scene.entry, stage.as_deref());
                let spot = Spot { x: 0, top: scholar::top(&block, 0) };
                let (scene, room) = (pen.scene, pen.room);
                scene.scholar.draw(pen.canvas, room, scene.on, &block, spot, pen.mouse, pen.pointer, true);
            }
            PageKind::Recipe { kind: Drawn::Here(RecipeKind::Viewer), slots, .. } => self.viewed(pen, slots),
            PageKind::Recipe { kind, slots, .. } => self.recipes(pen, kind, slots),
        }
    }

    /// `drawRecipe` of a page for a recipe viewer.
    fn viewed(&self, pen: &mut Pen<'_, '_, '_>, slots: &[Slot; 2]) {
        let host = pen.canvas.host;
        let now = host.millis();
        let ticks = now.saturating_sub(self.ticked.get()) >= 50;
        if ticks {
            self.ticked.set(now);
        }
        for at in (0..2).filter(|at| asks(&slots[*at])) {
            let place = self.places[at];
            if let Some(title) = &self.titles[at] {
                pen.moved([0.0, place.title as f32], 1.0, |pen| title.draw(pen.canvas, WHITE));
            }
            let [x, y, ..] = place.rect;
            let Some(preview) = &self.previews[at] else {
                pen.warning(
                    match crate::viewer::is_there() {
                        true => {
                            let what = Text::literal(described(host, &slots[at]));
                            Text::translate(i18n::RECIPE_PAGE_RECIPE_MISSING.to_owned(), vec![what])
                        }
                        false => word(i18n::RECIPE_PAGE_NO_RECIPE_VIEWER),
                    },
                    y,
                );
                continue;
            };
            let mut preview = preview.borrow_mut();
            if ticks {
                preview.tick(host);
            }
            if place.scale <= 0.0 {
                continue;
            }
            let on = [pen.mouse[0] - x, pen.mouse[1] - y];
            preview.draw(pen.canvas, [x, y], on, place.scale);
            if let Some(stack) = preview.item(host, on, place.scale) {
                pen.tell_item(&stack);
            }
        }
    }

    fn recipes(&self, pen: &mut Pen<'_, '_, '_>, kind: &Drawn, slots: &[Slot; 2]) {
        let Some(first) = &slots[0].shown else {
            // The original closes the game when the page doesn't name a recipe at all.
            if let Some(recipe) = &slots[0].recipe {
                let key = Text::literal(format!("ResourceKey[minecraft:recipe / {recipe}]"));
                let text = Text::translate(i18n::RECIPE_PAGE_RECIPE_MISSING.to_owned(), vec![key]);
                pen.warning(text, RECIPE[1] - 15);
            }
            return;
        };
        let y = RECIPE[1];
        let second = slots[1].shown.as_ref();
        let below = y + recipe_height(kind) - if self.titles[1].is_none() { 10 } else { 0 };
        let kind = match kind {
            Drawn::Here(kind) => *kind,
            Drawn::There(page) => {
                pen.titles = self.titles.clone();
                for (at, y, shown) in [(0, y, Some(first)), (1, below, second)] {
                    if let Some(view) = shown.and_then(|shown| view(shown)) {
                        page.0.draw(pen, &view, [RECIPE[0], y], at == 1);
                    }
                }
                return;
            }
        };
        let lower = if matches!(kind, RecipeKind::Crafting | RecipeKind::Smithing) { 0 } else { 10 };
        pen.recipe(kind, first, y, [if lower == 0 { -5 } else { 0 }, lower], self.titles[0].as_ref());
        if let Some(second) = second {
            pen.recipe(kind, second, below, [below + lower - 10, lower], self.titles[1].as_ref());
        }
    }

    /// `renderEntity`.
    fn animal(&self, pen: &mut Pen<'_, '_, '_>, turned: f32) {
        let Some(mob) = &self.mob else { return };
        let [left, top] = pen.canvas.on_screen([FRAME[0] as f32, FRAME[1] as f32]);
        let rect = [left, top, left + FRAME[2] as f32, top + FRAME[3] as f32];
        let look = GuiEntityLook::Turned { yaw: yaw(turned), pitch: 0.0 };
        pen.canvas.flush();
        // What isn't alive isn't drawn, as in the original.
        engine::set_animal(Some(mob.pose));
        let mut draw = |[size, down]: [f32; 2]| pen.canvas.draw.entity(&mob.entity, GuiEntityView::new(rect, size, down, look));
        if mob.fits.get().is_none() && draw([SPECK, 0.0]).is_ok() {
            mob.fits.set(Some(fitting(engine::animal_size(), mob.scale, mob.offset)));
        }
        let done = mob.fits.get().map(draw);
        engine::set_animal(None);
        pen.canvas.animal |= done.is_some_and(|done| done.is_ok());
    }

    /// `renderDebugOverlay`.
    fn debug(&self, canvas: &mut Canvas<'_>, book: &Book) {
        let mut region = |[x, y, width, height]: Rect, fill: u32, line: u32| {
            canvas.fill(x, y, x + width, y + height, fill);
            canvas.outline(x, y, width, height, line);
        };
        region([0, 0, WIDE, HIGH], 0x2033_99FF, 0xFF33_99FF);
        if !self.goes_on && !matches!(self.page.kind, PageKind::Empty | PageKind::Scholarship { .. }) {
            region([0, 0, WIDE, self.text_y], 0x20FF_AA00, 0xFFFF_AA00);
            region(bounds(book, self.text_y, self.reserved), 0x2000_CC66, 0xFF00_CC66);
        }
    }
}

/// Java starts with the back of an animal, and turns it the other way round.
fn yaw(turned: f32) -> f32 {
    (180.0 - turned) % 360.0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Seen in both games: a cow at -45 looks to the right.
    #[test]
    fn animals_turn_as_in_java() {
        assert_eq!([0.0, -45.0, 180.0, 540.0].map(yaw), [180.0, 225.0, 0.0, 0.0]);
    }

    #[test]
    fn a_new_animal_looks_to_some_side() {
        let none = Compound::new();
        assert_eq!(stands(&none, 0.0), Pose::default());
        assert!((stands(&none, 1.0).head - 62.83).abs() < 0.01);
        let mut data = Compound::new();
        data.insert("Age".into(), Tag::Int(-1));
        assert_eq!(stands(&data, 0.5), Pose::default());
    }

    #[test]
    fn small_recipes_stand_in_the_middle() {
        assert_eq!(places(1, 1).collect::<Vec<_>>(), [[1, 1]]);
        assert_eq!(places(1, 3).collect::<Vec<_>>(), [[1, 0], [1, 1], [1, 2]]);
        assert_eq!(places(2, 2).collect::<Vec<_>>(), [[0, 0], [1, 0], [0, 1], [1, 1]]);
    }

    #[test]
    fn recipes_for_a_viewer_stand_under_each_other() {
        let asked = |titled, scale, size| Some(Asked { titled, scale, size });
        let places = |asked, room| {
            let (places, high) = viewer_places(asked, room);
            (places.map(|place| (place.title, place.rect)), high)
        };
        let none = (0, [0; 4]);
        assert_eq!(places([asked(false, 1.0, None), None], 155), ([(4, [0, 4, 0, 0]), none], 40));
        let both = [asked(true, 1.0, None), asked(false, 1.0, None)];
        assert_eq!(places(both, 155), ([(4, [0, 16, 0, 0]), (60, [0, 60, 0, 0])], 96));
        assert_eq!(places(both, 60).1, 56);
        // JEI's page for crafting is just as wide as a page of a book, and one that is wider gets smaller.
        assert_eq!(places([asked(true, 1.0, Some([124, 62])), None], 155), ([(4, [0, 16, 124, 62]), none], 74));
        assert_eq!(places([asked(false, 2.0, Some([248, 62])), None], 155), ([(4, [0, 4, 124, 31]), none], 31));
        // Both get smaller together when they are too high.
        let (stand, high) = viewer_places([asked(false, 1.0, Some([100, 200])), asked(false, 1.0, Some([50, 94]))], 155);
        assert_eq!(stand.map(|place| place.scale), [0.5; 2]);
        assert_eq!((stand[1].rect, high), ([49, 108, 25, 47], 151));
        // Without any place left nothing is drawn.
        let (stand, _) = viewer_places([asked(true, 1.0, Some([100, 200])), None], 12);
        assert_eq!((stand[0].scale, stand[0].rect), (0.0, [0, 16, 0, 0]));
    }
}
