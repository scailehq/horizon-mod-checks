//! Research in an entry: `EntryScholarshipController`, `EntryScholarshipRenderer` and `ScholarshipInteractions`.
use super::canvas::{Canvas, WHITE, holds};
use super::room::{Dressed, Go, Room, word};
use super::rows::{Block, Does, Grant, Manual, Pictured, Row, Study, painted};
use super::tip::Tip;
use crate::i18n;
use crate::looks;
use crate::marks::Address;
use crate::model::Entry;
use crate::model::theme::Sprite;
use crate::network::Act;
use crate::research::cost::Purse;
use crate::research::data::Group;
use crate::research::tooltip;
use mod_api::{ClientHost, EquipmentSlot, SoundPlay, Text};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

/// How wide a page is.
const WIDTH: i32 = 124;
const ROW: i32 = 18;
const SLOT: i32 = 16;
/// Where the pictures of a row begin.
const SLOTS_AT: i32 = 20;
/// The line above everything, and what is left free below it.
const SEPARATOR: [i32; 2] = [112, 7];
const CONTENT_AT: i32 = 7 + 3;
const CHECK: [i32; 2] = [10, 7];
/// How high the line with the stage and the button are.
const LINE: i32 = 10;
const ARROW: [i32; 2] = [5, 7];
const DARK: u32 = 0xFF2D_2716;
/// How long the button waits for an answer.
const PATIENCE: u64 = 3000;

/// Which block: that of a stage, or the entry's own with the stage that the player went back to.
type Key = (Option<String>, Option<usize>);

#[derive(Default)]
pub struct Scholar {
    browsed: Option<usize>,
    /// What the server was asked to complete, and when.
    completing: HashMap<String, (usize, u64)>,
    /// What was made since the last tick.
    made: RefCell<(i64, HashMap<Key, Arc<Block>>)>,
}

/// Where a block stands, in the dots of whoever draws it.
#[derive(Clone, Copy)]
pub struct Spot {
    pub x: i32,
    pub top: i32,
}

struct Slot<'a> {
    row: &'a Row,
    at: [i32; 2],
}

impl Slot<'_> {
    fn holds(&self, mouse: [f32; 2]) -> bool {
        holds([self.at[0], self.at[1], SLOT, SLOT], mouse)
    }
}

/// `Line`: some rows of one group, next to each other.
struct Line<'a> {
    group: &'a Group,
    first: bool,
    y: i32,
    rows: Vec<&'a Row>,
}

/// `StageGeometry`.
struct Stage {
    label: Text,
    text: [i32; 2],
    wide: i32,
    arrows: [[i32; 2]; 2],
    button: Option<[i32; 4]>,
}

fn play(host: &dyn ClientHost, sound: &str) {
    host.play_local_sound(&SoundPlay::ui(sound).with_volume(0.25), 0);
}

/// Calls `run` with everything that the player has and knows now.
fn study<T>(room: &Room<'_>, run: impl FnOnce(&Study<'_>) -> T) -> T {
    let host = room.host;
    let mut slots = host.local_inventory().unwrap_or_default();
    slots.resize(36, None);
    let worn = [EquipmentSlot::Feet, EquipmentSlot::Legs, EquipmentSlot::Chest, EquipmentSlot::Head, EquipmentSlot::OffHand];
    slots.extend(worn.map(|slot| host.local_equipment(slot)));
    let player = host.local_player();
    let purse = Purse {
        slots,
        selected: host.local_selected_slot().unwrap_or(0).into(),
        levels: player.and_then(|player| player.experience(host)).map_or(0, |experience| experience.level),
        free: player.and_then(|player| player.abilities(host)).is_some_and(|can| can.instabuild),
        fits: &|item, stack| crate::game::fits(host, item, stack),
        damageable: &|stack| crate::game::wears(host, stack),
    };
    let known = |id: &str| {
        let has = mod_api::Identifier::parse(id).is_ok_and(|id| host.local_advancement_progress(&id).is_some());
        room.me.advancements.get(id).filter(|_| has).cloned()
    };
    run(&Study {
        data: &room.shelf.research,
        state: room.state,
        books: &room.shelf.books,
        purse: &purse,
        name: &|stack| host.hover_name_text(stack).unwrap_or_default(),
        has_text: &|key| host.translate(key).is_some(),
        advancement: &known,
        may_grant: room.me.may_grant,
    })
}

// Where everything stands.

/// `rowCount`: how many lines a group needs, and how many rows go in each.
fn lines_of(count: usize) -> [usize; 2] {
    let most = (1 + (WIDTH - SLOTS_AT - SLOT) / 12).max(1) as usize;
    let lines = count.div_ceil(most);
    [lines, count.div_ceil(lines.max(1)).max(1)]
}

/// `iconStep`: they overlap when there are many.
fn step(count: usize) -> i32 {
    if count <= 1 { ROW } else { ((WIDTH - SLOTS_AT - SLOT) / (count as i32 - 1)).clamp(1, ROW) }
}

fn is_check_only(block: &Block) -> bool {
    block.complete && block.rows.is_empty()
}

fn manual(block: &Block) -> Option<&Manual> {
    block.stage.as_ref()?.manual.as_ref()
}

/// `contentY`, counted from the top of the block.
fn content_at(block: &Block) -> i32 {
    CONTENT_AT + if manual(block).is_some() { LINE + 2 } else { 0 }
}

fn content_height(block: &Block) -> i32 {
    if is_check_only(block) {
        return CHECK[1];
    }
    let mut groups: HashMap<&str, usize> = HashMap::new();
    for row in &block.rows {
        *groups.entry(&row.group).or_default() += 1;
    }
    groups.values().map(|count| lines_of(*count)[0] as i32 * ROW).sum()
}

/// `getBlockHeight`.
pub fn height(block: &Block) -> i32 {
    if block.is_empty() {
        return 0;
    }
    content_at(block) + content_height(block) + if block.stage.is_some() { LINE } else { 0 } + 2
}

/// `getBlockTop`: at the bottom of a page.
pub fn top(block: &Block, page_top: i32) -> i32 {
    page_top + 155 - height(block)
}

fn lines<'a>(groups: &'a [Group], block: &'a Block, top: i32) -> Vec<Line<'a>> {
    let mut y = top + content_at(block);
    let mut all = Vec::new();
    for group in groups {
        let rows: Vec<&Row> = block.rows.iter().filter(|row| row.group == group.id).collect();
        let [_, most] = lines_of(rows.len());
        for (number, rows) in rows.chunks(most).enumerate() {
            all.push(Line { group, first: number == 0, y, rows: rows.to_vec() });
            y += ROW;
        }
    }
    all
}

fn slots<'a>(lines: &[Line<'a>], x: i32) -> Vec<Slot<'a>> {
    let one = |line: &Line<'a>| {
        let (step, y) = (step(line.rows.len()), line.y + 1);
        let rows = line.rows.iter().enumerate();
        rows.map(|(at, row)| Slot { row, at: [x + SLOTS_AT + at as i32 * step, y] }).collect::<Vec<_>>()
    };
    lines.iter().flat_map(one).collect()
}

/// `stageGeometry`.
fn stage_at(host: &dyn ClientHost, block: &Block, spot: Spot) -> Option<Stage> {
    let stage = block.stage.as_ref()?;
    let numbers = [stage.index + 1, stage.total].map(|number| Text::literal(number.to_string()));
    let mut label = Text::translate(i18n::SCHOLARSHIP_STAGE_LINE.to_owned(), numbers.to_vec());
    if block.complete {
        let mut whole = Text::literal("");
        whole.children.extend([label, painted(Text::literal(" ✔"), "dark_green")]);
        label = whole;
    }
    let width = |text: &Text| host.text_width(text).unwrap_or_default();
    let y = spot.top + content_at(block) + content_height(block);
    let wide = width(&label);
    let x = spot.x + (WIDTH - wide) / 2;
    let arrow_y = y + (LINE - ARROW[1]) / 2;
    let button = manual(block).map(|_| {
        let labels = [i18n::SCHOLARSHIP_STAGE_COMPLETE, i18n::SCHOLARSHIP_STAGE_COMPLETING];
        let wide = labels.map(|label| width(&word(label))).into_iter().max().unwrap_or(0) + 6;
        [spot.x + (WIDTH - wide) / 2, spot.top + CONTENT_AT, wide, LINE]
    });
    Some(Stage {
        label,
        text: [x, y + 1],
        wide,
        arrows: [[x - 4 - ARROW[0], arrow_y], [x + wide + 4, arrow_y]],
        button,
    })
}

/// Whether the player can go to the stage before, and to the one after.
fn ways(block: &Block) -> [bool; 2] {
    let stage = block.stage.as_ref().filter(|stage| stage.navigable);
    stage.map_or([false; 2], |stage| [stage.index > 0, stage.index < stage.last])
}

fn on_arrow([x, y]: [i32; 2], mouse: [f32; 2]) -> bool {
    holds([x, y, ARROW[0], ARROW[1]], mouse)
}

impl Scholar {
    /// `onResearchStateChanged`.
    pub fn forget(&mut self) {
        self.browsed = None;
        self.made.borrow_mut().1.clear();
    }

    /// `getBuiltBlock`. The original makes them again for every picture, this for every tick.
    fn made(&self, room: &Room<'_>, entry: &Entry, key: Key) -> Arc<Block> {
        let mut made = self.made.borrow_mut();
        if made.0 != room.clock.ticks {
            *made = (room.clock.ticks, HashMap::new());
        }
        let make = |(stage, browsed): &Key| match (stage, entry.research()) {
            (Some(stage), _) => match crate::ids::parse(stage) {
                Ok(stage) => study(room, |study| study.stage(&stage)),
                Err(_) => Block::default(),
            },
            (None, Some(research)) => study(room, |study| study.research(&research.node, *browsed)),
            (None, None) => Block::default(),
        };
        made.1.entry(key).or_insert_with_key(|key| Arc::new(make(key))).clone()
    }

    /// `getBlock`.
    pub fn block(&self, room: &Room<'_>, entry: &Entry, stage: Option<&str>) -> Arc<Block> {
        match stage {
            Some(stage) => self.made(room, entry, (Some(stage.to_owned()), None)),
            None => self.made(room, entry, (None, self.browsed)),
        }
    }

    /// `getBlockMaxHeight`: as high as the highest stage, so that texts stay where they are.
    pub fn most(&self, room: &Room<'_>, entry: &Entry, stage: Option<&str>) -> i32 {
        let block = self.block(room, entry, stage);
        let stages = block.stage.as_ref().filter(|_| stage.is_none()).map_or(0, |stage| stage.total);
        let others = (0..stages).map(|stage| height(&self.made(room, entry, (None, Some(stage)))));
        others.fold(height(&block), i32::max)
    }

    fn is_completing(&self, host: &dyn ClientHost, manual: &Manual) -> bool {
        let asked = self.completing.get(&manual.node);
        asked.is_some_and(|(stage, at)| *stage == manual.stage && host.millis().saturating_sub(*at) <= PATIENCE)
    }

    /// `render`. `mouse` is in the same dots as `spot`, `pointer` in those of the window. Nothing answers the mouse
    /// when `awake` is false.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        canvas: &mut Canvas<'_>,
        room: &Room<'_>,
        on: &Dressed,
        block: &Block,
        spot: Spot,
        mouse: [i32; 2],
        pointer: [i32; 2],
        awake: bool,
    ) {
        if block.is_empty() {
            return;
        }
        let mouse = mouse.map(|side| side as f32);
        let hint = |canvas: &mut Canvas<'_>, lines: Vec<Text>| canvas.hint(Tip::new(lines, pointer));
        let left = spot.x + (WIDTH - SEPARATOR[0]) / 2;
        canvas.sprite(&on.looks.get(looks::SCHOLARSHIP_SEPARATOR), left, spot.top);
        if awake && holds([left, spot.top, SEPARATOR[0], SEPARATOR[1]], mouse) {
            hint(canvas, [block.title.clone()].into_iter().chain(block.description.clone()).collect());
        }
        if is_check_only(block) {
            let at = [spot.x + (WIDTH - CHECK[0]) / 2, spot.top + content_at(block)];
            canvas.sprite(&on.looks.get(looks::SCHOLARSHIP_CHECK), at[0], at[1]);
            if awake && holds([at[0], at[1], CHECK[0], CHECK[1]], mouse) {
                hint(canvas, vec![word(i18n::SCHOLARSHIP_COMPLETE)]);
            }
        } else {
            self.draw_rows(canvas, room, on, block, spot, mouse, pointer, awake);
        }
        let (Some(line), Some(at)) = (&block.stage, stage_at(room.host, block, spot)) else { return };
        canvas.text(&at.label, at.text[0], at.text[1], DARK, false);
        let arts = [looks::SMALL_PREVIOUS_PAGE, looks::SMALL_NEXT_PAGE];
        for ((shown, arrow), art) in ways(block).into_iter().zip(at.arrows).zip(arts) {
            if shown {
                canvas.sprite(&on.looks.button(art, on_arrow(arrow, mouse)), arrow[0], arrow[1]);
            }
        }
        if awake && holds([at.text[0], at.text[1], at.wide, super::words::LINE], mouse) {
            let mut lines = vec![line.title.clone()];
            lines.extend(line.description.clone());
            if let Some(manual) = &line.manual {
                if !manual.ready {
                    lines.push(painted(word(i18n::SCHOLARSHIP_STAGE_MANUAL), "gray"));
                }
                lines.extend(study(room, |study| study.costs(&manual.cost, i18n::SCHOLARSHIP_COSTS)));
            }
            hint(canvas, lines);
        }
        let (Some(manual), Some(button)) = (line.manual.as_ref().filter(|manual| manual.ready), at.button) else { return };
        let completing = self.is_completing(room.host, manual);
        let enabled = !completing && study(room, |study| study.affords(&manual.cost));
        let hovered = holds(button, mouse);
        let art = match (enabled, hovered) {
            (false, _) => looks::COMPLETE_DISABLED,
            (true, true) => looks::COMPLETE_HOVER,
            _ => looks::COMPLETE,
        };
        canvas.sprite_in(&on.looks.get(art), button);
        let label = if completing { i18n::SCHOLARSHIP_STAGE_COMPLETING } else { i18n::SCHOLARSHIP_STAGE_COMPLETE };
        let label = word(label);
        let x = button[0] + (button[2] - canvas.width(&label)) / 2;
        canvas.text(&label, x, button[1] + 1, if enabled { DARK } else { 0xFF8A_8577 }, false);
        if awake && hovered && !completing {
            let mut lines = vec![word(i18n::SCHOLARSHIP_STAGE_COMPLETE_HINT)];
            lines.extend(study(room, |study| study.costs(&manual.cost, i18n::SCHOLARSHIP_COSTS)));
            hint(canvas, lines);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_rows(
        &self,
        canvas: &mut Canvas<'_>,
        room: &Room<'_>,
        on: &Dressed,
        block: &Block,
        spot: Spot,
        mouse: [f32; 2],
        pointer: [i32; 2],
        awake: bool,
    ) {
        let lines = lines(&room.shelf.research.groups, block, spot.top);
        for line in lines.iter().filter(|line| line.first) {
            let (x, y) = (spot.x, line.y + (ROW - SLOT) / 2);
            canvas.sprite_tinted(&Sprite::new(line.group.icon.clone(), SLOT, SLOT), x, y, 0x55FF_FFFF);
            if awake && holds([x, y, SLOT, SLOT], mouse) {
                let description = line.group.description.clone().map(|text| painted(text, "gray"));
                let lines = [line.group.title.clone()].into_iter().chain(description).collect();
                canvas.hint(Tip::new(lines, pointer));
            }
            let from = SLOT + 1;
            let place = [x + from, line.y + (ROW - 3) / 2, WIDTH - from, 3];
            canvas.sprite_in(&on.looks.get(looks::SCHOLARSHIP_ROW_LINE), place);
        }
        let slots = slots(&lines, spot.x);
        for Slot { at: [x, y], .. } in slots.iter().filter(|slot| awake && slot.row.does.is_some() && slot.holds(mouse)) {
            canvas.fill(x - 1, y - 1, x + SLOT + 1, y + SLOT + 1, 0x332D_2716);
        }
        for Slot { row, at: [x, y] } in &slots {
            let second = room.host.millis() / 1000;
            match row.icons.get(second as usize % row.icons.len().max(1)) {
                Some(Pictured::Stack(stack)) => canvas.item_told(stack, *x, *y, None),
                Some(Pictured::Icon(icon)) => canvas.icon(icon, *x, *y),
                None => {}
            }
        }
        for slot in &slots {
            let Slot { row, at: [x, y] } = slot;
            if row.met {
                let check = on.looks.get(looks::SCHOLARSHIP_CHECK);
                canvas.sprite(&check, x + SLOT - CHECK[0], y + SLOT - CHECK[1]);
            } else if let Some([_, most]) = row.progress {
                let count = Text::literal(most.to_string());
                let wide = canvas.width(&count);
                canvas.text(&count, x + 17 - wide, y + 9, WHITE, true);
            }
            if awake && slot.holds(mouse) {
                let standard;
                let lines = match row.tooltip.as_ref().or(on.book.scholarship_tooltip.as_ref()) {
                    Some(lines) => lines,
                    None => {
                        standard = tooltip::standard();
                        &standard
                    }
                };
                let say = |text: &Text| room.host.text_string(text).unwrap_or_default();
                canvas.hint(Tip::new(study(room, |study| study.tooltip(lines, row, block, &say)), pointer));
            }
        }
    }

    /// `click`. `place` is where the player can come back to.
    pub fn click(
        &mut self,
        room: &mut Room<'_>,
        entry: &Entry,
        block: &Block,
        spot: Spot,
        mouse: [f32; 2],
        place: Address,
    ) -> bool {
        if let Some(at) = stage_at(room.host, block, spot) {
            let [back, on] = ways(block);
            if back && on_arrow(at.arrows[0], mouse) {
                return self.browse(room, entry, -1);
            }
            if on && on_arrow(at.arrows[1], mouse) {
                return self.browse(room, entry, 1);
            }
            if let Some(manual) = manual(block).filter(|manual| manual.ready)
                && at.button.is_some_and(|button| holds(button, mouse))
            {
                self.complete(room, manual);
                return true;
            }
        }
        let research = room.shelf.clone();
        let lines = lines(&research.research.groups, block, spot.top);
        let slots = slots(&lines, spot.x);
        let Some(row) = slots.iter().find(|slot| slot.holds(mouse)).map(|slot| slot.row) else { return false };
        if let Some(grant) = row.grant.as_ref().filter(|_| room.shift() && !row.met && room.me.may_grant) {
            room.go(Go::Tell(match grant.clone() {
                Grant::Fact(fact) => Act::GrantFact { fact },
                Grant::Value(value, to) => Act::RaiseValue { value, to },
            }));
            play(room.host, "minecraft:ui.button.click");
            return true;
        }
        match &row.does {
            Some(Does::Perform { node, fact, action }) => {
                let can = study(room, |study| study.unavailable(action).is_none() && study.affords(&action.cost));
                if can {
                    room.go(Go::Tell(Act::Perform { node: node.clone(), fact: fact.clone() }));
                }
                play(room.host, if can { "minecraft:ui.button.click" } else { "minecraft:entity.villager.no" });
            }
            Some(Does::Open { book, entry }) => {
                room.go(Go::Remember(place));
                let category = room.shelf.book(book).and_then(|book| book.entry(entry)).map(|entry| entry.category.clone());
                room.go(Go::Jump(Address::exactly(book, category.as_deref(), Some(entry), 0)));
            }
            None => return false,
        }
        true
    }

    /// `browseStage`. It always goes through the entry's own stages.
    fn browse(&mut self, room: &Room<'_>, entry: &Entry, by: i32) -> bool {
        let block = self.block(room, entry, None);
        let Some(stage) = block.stage.as_ref().filter(|stage| stage.navigable) else { return false };
        let to = (stage.index as i32 + by).clamp(0, stage.last as i32) as usize;
        if to != stage.index {
            self.browsed = (to != stage.last).then_some(to);
        }
        true
    }

    /// `completeStage`.
    fn complete(&mut self, room: &mut Room<'_>, manual: &Manual) {
        if self.is_completing(room.host, manual) {
            return;
        }
        if !study(room, |study| study.affords(&manual.cost)) {
            return play(room.host, "minecraft:entity.villager.no");
        }
        self.completing.insert(manual.node.clone(), (manual.stage, room.host.millis()));
        room.go(Go::Tell(Act::CompleteStage { node: manual.node.clone() }));
        play(room.host, "minecraft:ui.button.click");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn many_rows_share_a_line_until_it_is_full() {
        assert_eq!(lines_of(0), [0, 1]);
        assert_eq!(lines_of(8), [1, 8]);
        assert_eq!(lines_of(9), [2, 5]);
        assert_eq!([step(1), step(5), step(6), step(8)], [18, 18, 17, 12]);
    }
}
