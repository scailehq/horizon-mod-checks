//! Texts on a page: where their lines go, and what is under the mouse.
use super::canvas::{Canvas, Rect};
use super::room::in_font;
use crate::model::theme::Theme;
use crate::model::{Book, Words};
use crate::wrap::{self, Letters};
use mod_api::text::TextStyle;
use mod_api::{ClientHost, Text};

/// `Font.lineHeight`.
pub const LINE: i32 = 9;
/// `MAX_TITLE_WIDTH`.
const TITLE: f32 = 120.0;

/// Lines under each other, all of the same size.
#[derive(Clone, Debug, Default)]
pub struct Block {
    pub lines: Vec<Text>,
    at: [f32; 2],
    /// Where the pose stands after it was moved and scaled.
    from: [f32; 2],
    scale: f32,
}

impl Block {
    pub fn plain(lines: Vec<Text>, x: i32, y: i32) -> Block {
        Block { lines, at: [x as f32, y as f32], from: [0.0; 2], scale: 1.0 }
    }

    /// `renderBookTextHolder`: made smaller until it fits.
    pub fn fitting(host: &dyn ClientHost, words: &Words, [x, y, width, height]: Rect) -> Block {
        let lines = match words {
            Words::Ready(text) => wrap::split(host, text, width),
            Words::Rendered { lines, .. } => {
                let letters: Vec<Letters> = lines.iter().map(|line| Letters::of(host, &line.text)).collect();
                let wide = |letters: &str, style: &TextStyle| wrap::wide(host, letters, style);
                let wrap = |scale: f32| -> Vec<Text> {
                    let (most, in_list) = ((width as f32 / scale) as i32, ((width - 10) as f32 / scale) as i32);
                    let all = lines.iter().zip(&letters);
                    all.flat_map(|(line, letters)| wrap::paragraph(line, letters, most, in_list, &wide)).collect()
                };
                let scale = fit(width, height, &|scale| wrap(scale).len());
                let [left, top] = [x as f32, y as f32];
                let from = if scale < 1.0 { [left - left * scale, top - top * scale] } else { [0.0; 2] };
                return Block { lines: wrap(scale), at: [left, top], from, scale: scale.min(1.0) };
            }
            Words::Key(_) => Vec::new(),
        };
        Block::plain(lines, x, y)
    }

    /// `wrapForSplit`: never smaller, however long it is.
    pub fn full(host: &dyn ClientHost, words: &Words, x: i32, y: i32, width: i32) -> Block {
        let width = width.max(1);
        let lines = match words {
            Words::Ready(text) => wrap::split(host, text, width),
            Words::Rendered { lines, .. } => {
                let wide = |letters: &str, style: &TextStyle| wrap::wide(host, letters, style);
                let one = |line| wrap::paragraph(line, &Letters::of(host, &line.text), width, width - 10, &wide);
                lines.iter().flat_map(one).collect()
            }
            Words::Key(_) => Vec::new(),
        };
        Block::plain(lines, x, y)
    }

    /// `renderTitle`: one line around the middle, made smaller when it is too long.
    pub fn title(host: &dyn ClientHost, words: &Words, font: &str, x: i32, y: i32) -> Block {
        let mut line = Text::literal("");
        match words {
            Words::Ready(text) => {
                line = in_font(line, font);
                line.children.push(text.clone());
            }
            Words::Rendered { lines, .. } => line.children = lines.iter().map(|line| line.text.clone()).collect(),
            Words::Key(_) => {}
        }
        let wide = host.text_width(&line).unwrap_or_default() as f32;
        let scale = (TITLE / wide).min(1.0);
        let top = y as f32;
        let at = [x as f32 - wide * scale / 2.0, top + LINE as f32 * (1.0 - scale)];
        let from = [0.0, if scale < 1.0 { top - top * scale } else { 0.0 }];
        Block { lines: vec![line], at, from, scale }
    }

    pub fn draw(&self, canvas: &mut Canvas<'_>, color: u32) {
        canvas.push();
        canvas.shift(self.from[0], self.from[1]);
        canvas.scale(self.scale);
        for (number, line) in self.lines.iter().enumerate() {
            canvas.text_at(line, self.at[0], self.at[1] + (number as i32 * LINE) as f32, color, false);
        }
        canvas.pop();
    }

    /// `ClickableStyleFinder`: the style of what can be clicked under the mouse.
    pub fn hit(&self, host: &dyn ClientHost, mouse: [f32; 2]) -> Option<TextStyle> {
        // Whole dots of the screen, as Java asks it.
        let at = [0, 1].map(|axis| (mouse[axis].trunc() - self.from[axis]) / self.scale - self.at[axis]);
        if at[0] < 0.0 || at[1] < 0.0 {
            return None;
        }
        let line = self.lines.get((at[1] / LINE as f32) as usize)?;
        style_at(host, line, at[0])
    }
}

fn style_at(host: &dyn ClientHost, line: &Text, at: f32) -> Option<TextStyle> {
    let mut from = 0.0;
    let mut letters = String::new();
    let all = host.text_visual_order(line).unwrap_or_default();
    for (number, letter) in all.iter().enumerate() {
        letters.extend(char::from_u32(letter.scalar));
        if all.get(number + 1).is_some_and(|next| next.style == letter.style) {
            continue;
        }
        let to = from + wrap::wide(host, &letters, &letter.style);
        if (from..to).contains(&at) {
            return letter.style.click.is_some().then(|| letter.style.clone());
        }
        from = to;
        letters.clear();
    }
    None
}

/// `getBookTextHolderScaleForRenderSize`: `count` says how many lines there are at a size.
fn fit(width: i32, height: i32, count: &dyn Fn(f32) -> usize) -> f32 {
    if width <= 0 || height <= 0 {
        return 1.0;
    }
    let mut scale = 1.0_f32;
    loop {
        let high = count(scale) as f32 * LINE as f32 * scale;
        // One step further than what was measured, as the original.
        scale -= 0.01;
        if high <= height as f32 || scale <= 0.01 {
            return scale;
        }
    }
}

/// `applyTextOffset`: a theme moves its texts.
fn offset([by_x, by_y, by_width, by_height]: [i32; 4], [x, y, width, height]: Rect) -> Rect {
    [x + by_x, y + by_y, width + by_width - by_x, height + by_height - by_y]
}

pub fn in_book(theme: &Theme, rect: Rect) -> Rect {
    offset(theme.layout.book_text, rect)
}

pub fn in_index(theme: &Theme, rect: Rect) -> Rect {
    offset(theme.layout.index_text, rect)
}

/// `CONTINUATION_TEXT_Y`, `continuationBounds`.
pub fn continuation(book: &Book) -> Rect {
    in_book(&book.theme, [0, -4, 124, 155 + 4])
}

/// `capacityForHeight` and `chunkLines`: the lines of each page that a text goes on.
pub fn pieces(mut lines: Vec<Text>, first: i32, others: i32) -> Vec<Vec<Text>> {
    let [first, others] = [first, others].map(|height| (height / LINE).max(1) as usize);
    let mut pieces = Vec::new();
    let mut most = first;
    while lines.len() > most {
        let rest = lines.split_off(most);
        pieces.push(std::mem::replace(&mut lines, rest));
        most = others;
    }
    pieces.push(lines);
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_text_goes_on_the_next_page() {
        let lines = |count: usize| (0..count).map(|number| Text::literal(number.to_string())).collect();
        let sizes = |count, first| pieces(lines(count), first, 90).iter().map(Vec::len).collect::<Vec<_>>();
        assert_eq!(sizes(0, 45), [0]);
        assert_eq!(sizes(5, 45), [5]);
        assert_eq!(sizes(26, 45), [5, 10, 10, 1]);
        assert_eq!(sizes(3, -20), [1, 2]);
    }

    #[test]
    fn a_text_gets_smaller_until_it_fits() {
        // The original always takes one step more than it needs.
        assert!((fit(100, 90, &|_| 10) - 0.99).abs() < 1e-5);
        assert!((fit(100, 81, &|_| 10) - 0.89).abs() < 0.011);
        assert_eq!(fit(100, 0, &|_| 10), 1.0);
    }
}
