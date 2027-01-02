//! Breaks a text into lines, `TextWrapper` and `MarkdownComponentRenderUtils`. The original asks Java's own
//! `BreakIterator` where a line may end, so that is what `ends` does.
use crate::markdown::Paragraph;
use finl_unicode::categories::{CharacterCategories, MinorCategory};
use mod_api::text::TextStyle;
use mod_api::{ClientHost, Text};

/// Letters that stay with what is before them, next to closing brackets.
const AFTER: &str = "!%:;?\u{a2}\u{b0}\u{66a}\u{2030}\u{2031}\u{2032}\u{2033}\u{2034}\u{2103}\u{2105}\u{2109}\u{3001}\u{3002}\u{3005}\
    \u{3041}\u{3043}\u{3045}\u{3047}\u{3049}\u{3063}\u{3083}\u{3085}\u{3087}\u{308e}\u{309b}\u{309c}\u{309d}\u{309e}\u{30a1}\u{30a3}\
    \u{30a5}\u{30a7}\u{30a9}\u{30c3}\u{30e3}\u{30e5}\u{30e7}\u{30ee}\u{30f5}\u{30f6}\u{30fc}\u{30fd}\u{30fe}\u{ff01}\u{ff05}\u{ff0c}\
    \u{ff0e}\u{ff1a}\u{ff1b}\u{ff1f}";

/// Letters that a line can end before and after.
const WHOLE: [(u32, u32); 7] = [
    (0x3041, 0x3094),
    (0x30a1, 0x30fa),
    (0x4e00, 0x9fa5),
    (0xac00, 0xd7a3),
    (0xf900, 0xfa2d),
    (0xfa30, 0xfa6a),
    (0xfa70, 0xfad9),
];

/// What Java does after each kind of letter: `/` when the piece can't go on, everything else is the next row. Found by
/// asking Java about every combination, and compared with it for 800,000 texts.
/// Columns: space, end of line, return, closing, `"`, other, `$`, opening, `.`, dash, digit, no-break space, accent,
/// invisible, danda, ideograph, sound mark, `(`, `)`.
const ROWS: [&[u8; 19]; 36] = [
    b"12345675489a65bc454",
    b"123////////ad1//de/",
    b"/////////////2/////",
    b"/2///////////3/////",
    b"12344/f/4//ad4//4e4",
    b"12345675489a65/c454",
    b"123446f/4g6a66//4e4",
    b"123476774h9a67/c474",
    b"123/i/ji/8kad8//dl/",
    b"123446f/mg9a69//4e4",
    b"f234f6nf4o9a6a/c4f4",
    b"///////////////////",
    b"12344/f/4g/adc//4e4",
    b"/23/////////dd//de/",
    b"/////////////e////p",
    b"1234f6nf4o9a6f/c4f4",
    b"123///f//g/adg//de/",
    b"123/i/qi/rkadh//dl/",
    b"////i/ii/ik//i///i/",
    b"1234j6sj4t9a6j/c4j4",
    b"12344/f/mgkadk//4e4",
    b"////i/ii/ik//l///ip",
    b"12344/f/4/kadm//4e4",
    b"u234f6ff4o9/6n/c4f4",
    b"123/i/vi/okado//dl/",
    b"/23pp///p///wp//p/p",
    b"u234s6ssmx9/6q/c4s4",
    b"1234y/qimrkadr//4l4",
    b"u234s6ss4x9/6s/c4s4",
    b"123/i/si/tkadt//dl/",
    b"u23/////////du//de/",
    b"u234v6ff4o9/6v/c4f4",
    b"/23/////////ww//w//",
    b"u23/i/si/zk/dx//dl/",
    b"1234y/si4ikady//4l4",
    b"u23/i/ii/zk/dz//dl/",
];

/// Rows where a piece can't end yet: something still has to follow, or it ended earlier.
const OPEN: [usize; 3] = [14, 18, 21];

fn column(letter: char) -> usize {
    use MinorCategory as Kind;
    match letter {
        '\u{3}' | '\t' | '\n' | '\u{c}' | '\u{2028}' | '\u{2029}' => return 1,
        '\r' => return 2,
        '"' => return 4,
        '(' => return 17,
        ')' => return 18,
        '$' | '\'' => return 6,
        '.' | ',' => return 8,
        '\u{ad}' => return 9,
        '\u{a0}' | '\u{f0c}' | '\u{2007}' | '\u{2011}' | '\u{202f}' | '\u{feff}' => return 11,
        '\u{964}' | '\u{965}' => return 14,
        '\u{3099}' | '\u{309a}' => return 16,
        _ if AFTER.contains(letter) => return 3,
        _ if WHOLE.iter().any(|(from, to)| (*from..=*to).contains(&(letter as u32))) => return 15,
        _ => {}
    }
    match letter.get_minor_category() {
        Kind::Zs | Kind::Cc => 0,
        Kind::Pe | Kind::Pf => 3,
        Kind::Sc | Kind::Ps | Kind::Pi => 7,
        Kind::Pd => 9,
        Kind::Nd | Kind::No => 10,
        Kind::Mn | Kind::Me => 12,
        Kind::Cf => 13,
        _ => 5,
    }
}

/// Where each piece ends that stays together.
fn ends(letters: &[char]) -> Vec<usize> {
    let mut ends = Vec::new();
    let mut start = 0;
    while start < letters.len() {
        let mut row = 0;
        let mut end = start + 1;
        for (at, letter) in letters.iter().enumerate().skip(start) {
            let Some(next) = char::from(ROWS[row][column(*letter)]).to_digit(36) else { break };
            row = next as usize;
            if !OPEN.contains(&row) {
                end = at + 1;
            }
        }
        ends.push(end);
        start = end;
    }
    ends
}

/// A text as its letters, and up to where each style goes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Letters {
    pub letters: Vec<char>,
    pub styles: Vec<(usize, TextStyle)>,
}

impl Letters {
    fn add(&mut self, letters: impl Iterator<Item = char>, style: &TextStyle) {
        self.letters.extend(letters);
        let end = self.letters.len();
        match self.styles.last_mut() {
            Some((before, _)) if *before == end => {}
            Some((before, last)) if last == style => *before = end,
            _ if end == 0 => {}
            _ => self.styles.push((end, style.clone())),
        }
    }

    /// `normalize`.
    pub fn of(host: &dyn ClientHost, text: &Text) -> Letters {
        let mut all = Letters::default();
        if host.language_right_to_left() {
            // Letters in the order they are read in, which the game only tells for a whole piece.
            all.pieces(host, text, &TextStyle::default());
        } else {
            for letter in host.text_visual_order(text).unwrap_or_default() {
                all.add(char::from_u32(letter.scalar).into_iter(), &letter.style);
            }
        }
        all
    }

    fn pieces(&mut self, host: &dyn ClientHost, text: &Text, above: &TextStyle) {
        let style = over(&text.style, above);
        let mut own = text.clone();
        own.children.clear();
        self.add(host.text_string(&own).unwrap_or_default().chars(), &style);
        text.children.iter().for_each(|child| self.pieces(host, child, &style));
    }

    /// `cut` of the letters from `start` to `end`, each with one style.
    fn runs(&self, start: usize, end: usize) -> impl Iterator<Item = (String, &TextStyle)> {
        let mut from = 0;
        self.styles.iter().filter_map(move |(to, style)| {
            let (first, last) = (start.max(from), end.min(*to));
            from = *to;
            (first < last).then(|| (self.letters[first..last].iter().collect(), style))
        })
    }
}

/// `Style.applyTo`: what `style` doesn't say comes from `above`.
pub fn over(style: &TextStyle, above: &TextStyle) -> TextStyle {
    let mut all = style.clone();
    macro_rules! take {
        ($($part:ident)*) => { $(all.$part = all.$part.or_else(|| above.$part.clone());)* };
    }
    take!(color shadow_color bold italic underlined strikethrough obfuscated click hover insertion font);
    all
}

/// One line. `wrapped` when it goes on from the line before.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub text: Text,
    pub wrapped: bool,
}

/// How wide letters in a style are.
pub type Width<'a> = &'a dyn Fn(&str, &TextStyle) -> f32;

struct Atom {
    start: usize,
    end: usize,
    content: f32,
    trailing: f32,
    /// It ends with the end of a line.
    forced: bool,
    next: usize,
}

struct Wrapper<'a> {
    text: &'a Letters,
    width: Width<'a>,
}

impl Wrapper<'_> {
    fn trimmed(&self, start: usize, end: usize) -> usize {
        let last = self.text.letters[start..end].iter().rposition(|letter| !matches!(letter, ' ' | '\r'));
        last.map_or(start, |last| start + last + 1)
    }

    fn wide(&self, start: usize, end: usize) -> f32 {
        self.text.runs(start, end).map(|(letters, style)| (self.width)(&letters, style)).sum()
    }

    fn atom(&self, start: usize, end: usize, forced: bool, next: usize) -> Atom {
        let content = self.trimmed(start, end);
        Atom { start, end, content: self.wide(start, content), trailing: self.wide(content, end), forced, next }
    }

    fn line(&self, start: usize, end: usize, wrapped: bool) -> Line {
        let end = self.trimmed(start, end.max(start));
        let mut text = Text::literal("");
        text.children = self.text.runs(start, end).map(|(letters, style)| Text::literal(letters).with_style(style.clone())).collect();
        Line { text, wrapped }
    }

    fn lines(&self, most: i32) -> Vec<Line> {
        let most = most.max(1) as f32;
        let letters = &self.text.letters;
        let mut atoms = Vec::new();
        let mut start = 0;
        for end in ends(letters) {
            let forced = letters[end - 1] == '\n';
            let content = if forced { end - 1 } else { end };
            let trimmed = self.trimmed(start, content);
            if trimmed > start && self.wide(start, trimmed) > most {
                // Too long for a line of its own: it breaks anywhere.
                atoms.extend((start..content).map(|at| {
                    let last = at + 1 == content;
                    self.atom(at, at + 1, last && forced, if last { end } else { at + 1 })
                }));
            } else {
                atoms.push(self.atom(start, content, forced, end));
            }
            start = end;
        }
        let mut lines = Vec::new();
        let (mut start, mut filled, mut done, mut pending) = (0, 0, 0.0, 0.0);
        let (mut has_content, mut wrapped, mut was_forced) = (false, false, false);
        for atom in atoms {
            if has_content && done + pending + atom.content > most {
                lines.push(self.line(start, filled, wrapped));
                (wrapped, start, done, pending, has_content) = (true, filled, 0.0, 0.0, false);
            }
            if !has_content && wrapped && !atom.forced && atom.start < atom.end && self.trimmed(atom.start, atom.end) == atom.start {
                (start, filled) = (atom.end, atom.end);
                continue;
            }
            done += pending + atom.content;
            pending = atom.trailing;
            filled = atom.end;
            has_content = true;
            if atom.forced {
                lines.push(self.line(start, filled, wrapped));
                (wrapped, was_forced, start, filled) = (false, true, atom.next, atom.next);
                (done, pending, has_content) = (0.0, 0.0, false);
            }
        }
        if has_content {
            lines.push(self.line(start, filled, wrapped));
        } else if was_forced {
            lines.push(Line { text: Text::literal(""), wrapped: false });
        }
        lines
    }
}

/// `TextWrapper.splitLines`.
pub fn lines(text: &Letters, most: i32, width: Width) -> Vec<Line> {
    Wrapper { text, width }.lines(most)
}

/// `Font.getSplitter().stringWidth` in the game.
pub fn wide(host: &dyn ClientHost, letters: &str, style: &TextStyle) -> f32 {
    host.text_width(&Text::literal(letters).with_style(style.clone())).unwrap_or_default() as f32
}

/// `TextWrapper.split`.
pub fn split(host: &dyn ClientHost, text: &Text, most: i32) -> Vec<Text> {
    let all = lines(&Letters::of(host, text), most, &|letters, style| wide(host, letters, style));
    all.into_iter().map(|line| line.text).collect()
}

/// `wrapComponents`: the lines of a paragraph, those of a list with their number or dot in front.
pub fn paragraph(paragraph: &Paragraph, text: &Letters, most: i32, most_in_list: i32, width: Width) -> Vec<Text> {
    let item = paragraph.item.as_ref();
    let prefix = item.and_then(|item| item.prefix.as_ref());
    let all = lines(text, if item.is_some() { most_in_list } else { most }, width);
    if all.is_empty() {
        return vec![prefix.cloned().unwrap_or_else(|| Text::literal(""))];
    }
    let put = |(number, line): (usize, Line)| {
        let leading = match (number, prefix, item) {
            (0, Some(prefix), _) => prefix.clone(),
            (_, _, Some(item)) if line.wrapped => Text::literal(format!("{}   ", item.indent)),
            _ => return line.text,
        };
        let mut whole = Text::literal("");
        whole.children = vec![leading, line.text];
        whole
    };
    all.into_iter().enumerate().map(put).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(text: &str, most: i32) -> Vec<String> {
        let mut letters = Letters::default();
        letters.add(text.chars(), &TextStyle::default());
        let lines = lines(&letters, most, &|letters, _| letters.chars().count() as f32);
        lines.iter().map(|line| line.text.children.iter().map(Text::plain).collect()).collect()
    }

    #[test]
    fn lines_end_at_words() {
        assert_eq!(said("one two  three", 7), ["one two", "three"]);
        assert_eq!(said("a well-known word", 7), ["a well-", "known", "word"]);
        assert_eq!(said("abcdefghij k", 4), ["abcd", "efgh", "ij k"]);
        assert_eq!(said("one\n\ntwo\n", 9), ["one", "", "two", ""]);
        assert_eq!(said("", 9), Vec::<String>::new());
    }

    /// `WRAP_IN` has one text in each line, as a JSON string.
    #[test]
    #[ignore = "only for comparing with Java"]
    fn boundaries() {
        let texts = std::fs::read_to_string(std::env::var("WRAP_IN").unwrap()).unwrap();
        let said = |line: &str| {
            let text: String = serde_json::from_str(line).unwrap();
            let letters: Vec<char> = text.chars().collect();
            format!("{:?}\n", ends(&letters))
        };
        std::fs::write(std::env::var("WRAP_OUT").unwrap(), texts.lines().map(said).collect::<String>()).unwrap();
    }
}
