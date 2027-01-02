//! The lines between entries of a category.
use super::canvas::{Canvas, Rect};
use super::room::{Clock, Dressed};
use crate::looks::{self, Art};
use crate::model::theme::Lines;
use crate::model::{Entry, Parent};
use crate::shelf::Shows;
use mod_api::GuiVertex;

/// `EntryConnectionRenderer`: pieces of 30 by 30 dots, with corners. Everything counts from where entry 0, 0 is.
pub fn pieces(canvas: &mut Canvas<'_>, on: &Dressed, entry: &Entry, parent: &Parent, from: &Entry) {
    if !parent.line || from.category != entry.category {
        return;
    }
    for (art, [x, y]) in plan(entry.at, from.at, parent) {
        let [left, top] = match art {
            looks::UP_ARROW => [0, -1],
            looks::DOWN_ARROW => [0, 1],
            looks::RIGHT_ARROW => [1, 0],
            looks::LEFT_ARROW => [-1, 0],
            _ => [0, 0],
        };
        canvas.sprite(&on.looks.get(art), x * 30 + left, y * 30 + top);
    }
}

/// Which pieces go where, from the parent to the entry.
fn plan([x, y]: [i32; 2], [from_x, from_y]: [i32; 2], parent: &Parent) -> Vec<(Art, [i32; 2])> {
    let mut all = Vec::new();
    let mut down = |x: i32, a: i32, b: i32| {
        all.extend((a.min(b) + 1..a.max(b)).map(|y| (looks::VERTICAL_LINE, [x, y])));
    };
    let far = [(x - from_x).abs(), (y - from_y).abs()];
    let (right_of, below) = (x > from_x, y > from_y);
    let mut arrow = None;
    if far[0] == 0 {
        down(from_x, y, from_y);
        arrow = Some(if from_y > y { (looks::UP_ARROW, [x, y + 1]) } else { (looks::DOWN_ARROW, [x, y - 1]) });
    }
    let mut across = |y: i32, a: i32, b: i32| {
        all.extend((a.min(b) + 1..a.max(b)).map(|x| (looks::HORIZONTAL_LINE, [x, y])));
    };
    if far[0] != 0 && far[1] == 0 {
        across(from_y, x, from_x);
        arrow = Some(if from_x > x { (looks::LEFT_ARROW, [x + 1, y]) } else { (looks::RIGHT_ARROW, [x - 1, y]) });
    }
    if far[0] != 0 && far[1] != 0 {
        let small = far[0] < 2 || far[1] < 2;
        // The end of a line that is one shorter, for a big corner. It may have to be turned around first.
        let short = |start: i32, end: i32| if start > end { (start, end + 1) } else { (start, end - 1) };
        let (corner, at) = if !parent.reversed {
            let (a, b) = if small { (from_x, x) } else { short(from_x, x) };
            across(from_y, a, b);
            let (a, b) = if small { (y, from_y) } else { short(y, from_y) };
            all.extend((a.min(b) + 1..a.max(b)).map(|y| (looks::VERTICAL_LINE, [x, y])));
            arrow = Some(if below { (looks::DOWN_ARROW, [x, y - 1]) } else { (looks::UP_ARROW, [x, y + 1]) });
            match (small, right_of, below) {
                (true, true, true) => (looks::SMALL_LEFT_DOWN, [x, from_y]),
                (true, true, false) => (looks::SMALL_LEFT_UP, [x, from_y]),
                (true, false, true) => (looks::SMALL_RIGHT_DOWN, [x, from_y]),
                (true, false, false) => (looks::SMALL_RIGHT_UP, [x, from_y]),
                (false, true, true) => (looks::LARGE_LEFT_DOWN, [x - 1, from_y]),
                (false, true, false) => (looks::LARGE_LEFT_UP, [x - 1, from_y - 1]),
                (false, false, true) => (looks::LARGE_RIGHT_DOWN, [x, from_y]),
                (false, false, false) => (looks::LARGE_RIGHT_UP, [x, from_y - 1]),
            }
        } else {
            let (a, b) = if small { (x, from_x) } else { short(x, from_x) };
            across(y, a, b);
            let (a, b) = if small { (from_y, y) } else { short(from_y, y) };
            all.extend((a.min(b) + 1..a.max(b)).map(|y| (looks::VERTICAL_LINE, [from_x, y])));
            arrow = Some(if right_of { (looks::RIGHT_ARROW, [x - 1, y]) } else { (looks::LEFT_ARROW, [x + 1, y]) });
            match (small, right_of, below) {
                (true, true, true) => (looks::SMALL_RIGHT_UP, [from_x, y]),
                (true, true, false) => (looks::SMALL_RIGHT_DOWN, [from_x, y]),
                (true, false, true) => (looks::SMALL_LEFT_UP, [from_x, y]),
                (true, false, false) => (looks::SMALL_LEFT_DOWN, [from_x, y]),
                (false, true, true) => (looks::LARGE_RIGHT_UP, [from_x, y - 1]),
                (false, true, false) => (looks::LARGE_RIGHT_DOWN, [from_x, y]),
                // The original puts this one beside the parent, not beside the entry. Only right when they are 2 apart.
                (false, false, true) => (looks::LARGE_LEFT_UP, [from_x - 1, from_y + 1]),
                (false, false, false) => (looks::LARGE_LEFT_DOWN, [from_x - 1, y]),
            }
        };
        all.push((corner, at));
    }
    all.extend(arrow.filter(|_| parent.arrow));
    all
}

/// What `direct` needs to know of the category.
pub struct View {
    pub inner: Rect,
    pub offset: [f32; 2],
    pub zoom: f32,
    pub screen: [i32; 2],
    pub gui_scale: f32,
}

/// `DirectEntryConnectionRenderer`: a line from one to the other, that moves while the entry is locked.
pub fn direct(canvas: &mut Canvas<'_>, look: &Lines, view: &View, clock: Clock, all: &[([i32; 2], Shows, [i32; 2], Shows)]) {
    // The original draws them in a picture of their own, and counts how thick they are by the size of the window.
    let thick = [0, 1].map(|axis| {
        look.width / 2.0 / view.gui_scale * view.inner[axis + 2] as f32 / view.screen[axis] as f32
    });
    let mut corners = Vec::new();
    for (entry, shows, parent, parent_shows) in all {
        let center = |at: [i32; 2]| [0, 1].map(|axis| (view.offset[axis] + at[axis] as f32 * 30.0 + 15.0) * view.zoom);
        let (start, end) = (center(*entry), center(*parent));
        if (start[0] - end[0]).abs() < 0.001 && (start[1] - end[1]).abs() < 0.001 {
            continue;
        }
        let color = match (shows, parent_shows) {
            (Shows::Unlocked, _) => look.connected,
            (_, Shows::Unlocked) => look.available,
            _ => look.discovered,
        };
        let wiggles = look.oscillation && *shows != Shows::Unlocked;
        let sideways = (entry[0] - parent[0]).abs() > (entry[1] - parent[1]).abs();
        let points = curve(start, end, sideways, wiggles.then_some(clock.total() * look.speed), look, color);
        for pair in points.windows(2) {
            segment(&mut corners, pair[0], pair[1], thick);
        }
    }
    canvas.triangles(corners);
}

/// Where a line goes and its colors.
fn curve(start: [f32; 2], end: [f32; 2], sideways: bool, time: Option<f32>, look: &Lines, color: u32) -> Vec<GuiVertex> {
    let far = [0, 1].map(|axis| f64::from(start[axis] - end[axis]));
    let length = ((far[0] * far[0] + far[1] * far[1]) as f32).sqrt();
    let steps = ((length / 2.0) as i32).max(1);
    let mut step = far.map(|far| (far / f64::from(steps)) as f32);
    let main = usize::from(!sideways);
    step[main] *= 2.0;
    let slower = 1.0 - 1.0 / steps as f32 * 3.0 / 2.0;
    let mut at = start;
    let mut points = Vec::new();
    for number in 0..=steps {
        let share = number as f32 / steps as f32;
        let (mut moved, mut alpha, mut tint) = ([0.0; 2], 0.6, color);
        if let Some(time) = time {
            let wave = |slow: f32| ((time + number as f32) / slow).sin() * look.amplitude * (1.0 - share);
            moved = [wave(7.0), wave(5.0)];
            tint = dimmed(color, 1.0 - share);
            alpha *= share;
        }
        let strong = (alpha * ((tint >> 24) as f32 / 255.0) * look.opacity).min(1.0);
        let place = if number == steps { end } else { at };
        let argb = ((strong * 255.0).floor() as u32) << 24 | dimmed(tint, look.brightness) & 0xFF_FFFF;
        points.push(GuiVertex { pos: [place[0] + moved[0], place[1] + moved[1]], argb });
        at = [at[0] - step[0], at[1] - step[1]];
        step[main] *= slower;
    }
    points
}

/// `ARGB.scaleRGB`.
fn dimmed(color: u32, by: f32) -> u32 {
    let part = |shift: u32| (((color >> shift & 0xFF) as f32 * by) as i32).clamp(0, 255) as u32;
    color & 0xFF00_0000 | part(16) << 16 | part(8) << 8 | part(0)
}

fn segment(all: &mut Vec<[GuiVertex; 3]>, from: GuiVertex, to: GuiVertex, thick: [f32; 2]) {
    let far = [to.pos[0] - from.pos[0], to.pos[1] - from.pos[1]];
    if thick[0] <= 0.0 || thick[1] <= 0.0 || (far[0] * far[0] + far[1] * far[1]).sqrt() <= 0.0001 {
        return;
    }
    // The way it goes is also measured by the size of the window.
    let far = [far[0] / thick[0], far[1] / thick[1]];
    let length = (far[0] * far[0] + far[1] * far[1]).sqrt();
    let side = [-far[1] / length * thick[0], far[0] / length * thick[1]];
    let corner = |point: GuiVertex, way: f32| GuiVertex {
        pos: [point.pos[0] + side[0] * way, point.pos[1] + side[1] * way],
        ..point
    };
    let four = [corner(from, 1.0), corner(from, -1.0), corner(to, -1.0), corner(to, 1.0)];
    all.push([four[0], four[1], four[2]]);
    all.push([four[2], four[3], four[0]]);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parent(reversed: bool) -> Parent {
        Parent { entry: String::new(), arrow: true, line: true, reversed }
    }

    #[test]
    fn straight_and_with_corners() {
        use looks::*;
        assert_eq!(
            plan([0, 3], [0, 0], &parent(false)),
            [(VERTICAL_LINE, [0, 1]), (VERTICAL_LINE, [0, 2]), (DOWN_ARROW, [0, 2])]
        );
        assert_eq!(plan([-2, 0], [0, 0], &parent(true)), [(HORIZONTAL_LINE, [-1, 0]), (LEFT_ARROW, [-1, 0])]);
        assert_eq!(plan([1, 1], [0, 0], &parent(false)), [(SMALL_LEFT_DOWN, [1, 0]), (DOWN_ARROW, [1, 0])]);
        assert_eq!(plan([1, 1], [0, 0], &parent(true)), [(SMALL_RIGHT_UP, [0, 1]), (RIGHT_ARROW, [0, 1])]);
        assert_eq!(
            plan([3, 3], [0, 0], &parent(false)),
            [(HORIZONTAL_LINE, [1, 0]), (VERTICAL_LINE, [3, 2]), (LARGE_LEFT_DOWN, [2, 0]), (DOWN_ARROW, [3, 2])]
        );
    }

    #[test]
    fn a_line_ends_at_the_parent() {
        let look = Lines {
            width: 2.0,
            opacity: 1.0,
            brightness: 1.0,
            oscillation: true,
            amplitude: 0.0,
            speed: 1.0,
            connected: 0,
            available: 0,
            discovered: 0,
        };
        let points = curve([0.0, 0.0], [40.0, 30.0], true, None, &look, 0xFFFF_FFFF);
        assert_eq!(points.len(), 26);
        assert_eq!((points[0].pos, points[25].pos), ([0.0, 0.0], [40.0, 30.0]));
        assert_eq!(points[0].argb, 0x99FF_FFFF);
        // It bends: in the middle it is further than half in the main direction.
        assert!(points[13].pos[0] > 25.0);
    }
}
