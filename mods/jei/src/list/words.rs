//! What is typed in the search box, cut into words: `SearchTokenizer`.
use crate::api::Matches;
use crate::config::{Search, SearchMode};

/// One word or operator. Places count characters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    /// What it says, without quotes and `\`.
    pub text: String,
    /// Whether what matches is left out: `-` is in front.
    pub exclusion: bool,
    /// Whether it is a `|`.
    pub operator: bool,
    /// Its first character.
    pub start: usize,
    /// Behind its last one.
    pub end: usize,
}

/// `tokenize`.
pub fn tokenize(text: &str) -> Vec<Token> {
    #[derive(Default)]
    struct Now {
        text: String,
        exclusion: bool,
        place: Option<(usize, usize)>,
    }
    impl Now {
        fn reach(&mut self, at: usize) {
            self.place = Some((self.place.map_or(at, |place| place.0), at + 1));
        }
    }
    fn add(tokens: &mut Vec<Token>, now: &Now) {
        let text = now.text.trim();
        if let Some((start, end)) = now.place
            && !text.is_empty()
        {
            tokens.push(Token { text: text.into(), exclusion: now.exclusion, operator: false, start, end });
        }
    }
    let is_sign = |text: &str| {
        let mut chars = text.chars();
        matches!((chars.next(), chars.next()), (Some(sign), None) if !sign.is_alphanumeric() && sign != '-' && sign != '|')
    };
    let mut tokens = Vec::new();
    let mut now = Now::default();
    let (mut quoted, mut escaped) = (false, false);
    for (at, char) in text.chars().enumerate() {
        if escaped {
            now.text.push(char);
            now.reach(at);
            escaped = false;
            continue;
        }
        match char {
            '\\' => {
                escaped = true;
                now.reach(at);
            }
            '"' if quoted => {
                now.reach(at);
                add(&mut tokens, &now);
                now = Now::default();
                quoted = false;
            }
            // JEI ends the word here, and the quote itself opens nothing.
            '"' if !now.text.is_empty() && !is_sign(&now.text) => {
                add(&mut tokens, &now);
                now = Now::default();
            }
            '"' => {
                quoted = true;
                now.reach(at);
            }
            _ if !quoted && char.is_whitespace() => {
                add(&mut tokens, &now);
                now = Now::default();
            }
            '|' if !quoted => {
                add(&mut tokens, &now);
                now = Now::default();
                tokens.push(Token { text: "|".into(), exclusion: false, operator: true, start: at, end: at + 1 });
            }
            '-' if !quoted && now.text.is_empty() => {
                now = Now { exclusion: true, place: Some((at, at + 1)), ..Now::default() };
            }
            _ => {
                now.reach(at);
                now.text.push(char);
            }
        }
    }
    add(&mut tokens, &now);
    tokens
}

/// `splitByOperators`: what is between the `|`s.
pub fn split(tokens: &[Token]) -> impl Iterator<Item = &[Token]> {
    tokens.split(|token| token.operator)
}

/// What a word is looked for in: `ElementSearchIndex`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// The name, and the other names mods gave it.
    Name,
    /// `@`.
    Mod,
    /// `#`.
    Tag,
    /// `$`.
    Tooltip,
    /// `%`.
    CreativeTab,
    /// `^`.
    Color,
    /// `&`.
    Identifier,
}

impl Kind {
    /// All of them, in JEI's order.
    pub const ALL: [Self; 7] = [Self::Name, Self::Mod, Self::Tag, Self::Tooltip, Self::CreativeTab, Self::Color, Self::Identifier];

    /// Its sign.
    pub fn sign(self) -> Option<char> {
        match self {
            Self::Name => None,
            Self::Mod => Some('@'),
            Self::Tag => Some('#'),
            Self::Tooltip => Some('$'),
            Self::CreativeTab => Some('%'),
            Self::Color => Some('^'),
            Self::Identifier => Some('&'),
        }
    }
    /// The translation that says what the sign does.
    pub fn description(self) -> &'static str {
        match self {
            Self::Name => "",
            Self::Mod => "jei.search.completion.prefix.modName",
            Self::Tag => "jei.search.completion.prefix.tag",
            Self::Tooltip => "jei.search.completion.prefix.tooltip",
            Self::CreativeTab => "jei.search.completion.prefix.creativeTab",
            Self::Color => "jei.search.completion.prefix.color",
            Self::Identifier => "jei.search.completion.prefix.identifier",
        }
    }
    /// Whether what it finds is suggested while typing.
    pub fn is_suggested(self) -> bool {
        self != Self::Tooltip
    }
    /// When it is looked in.
    pub fn mode(self, search: &Search) -> SearchMode {
        match self {
            Self::Name => SearchMode::Enabled,
            Self::Mod => search.mod_name,
            Self::Tag => search.tag,
            Self::Tooltip => search.tooltip,
            Self::CreativeTab => search.creative_tab,
            Self::Color => search.color,
            Self::Identifier => search.identifier,
        }
    }
    /// The one with this sign, unless it is turned off.
    pub fn of_sign(sign: char, search: &Search) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.sign() == Some(sign) && kind.mode(search) != SearchMode::Disabled)
    }
    /// `parseToken`: what a word looks for, and where. None for a sign alone.
    pub fn parse<'a>(word: &'a str, search: &Search) -> Option<(Self, &'a str)> {
        let first = word.chars().next()?;
        let Some(kind) = Self::of_sign(first, search) else { return Some((Self::Name, word)) };
        let rest = &word[first.len_utf8()..];
        (!rest.is_empty()).then_some((kind, rest))
    }
}

/// Where a word is in every text of one kind. All texts are in one, so that a search is one pass.
#[derive(Default)]
pub struct Index {
    text: String,
    ends: Vec<usize>,
    elements: Vec<Vec<u32>>,
}

/// Between two texts. Nobody can type it.
const BETWEEN: char = '\0';
/// Lucene, which JEI searches with, has no longer words.
const LONGEST: usize = 32766;

impl Index {
    /// `texts`: a text and whose it is.
    pub fn new(texts: impl IntoIterator<Item = (String, u32)>) -> Self {
        let mut index = Self::default();
        let mut known = std::collections::HashMap::<String, usize>::new();
        for (text, element) in texts {
            let text = text.trim();
            if text.is_empty() {
                continue;
            }
            if text.len() > LONGEST {
                crate::log::warn(format_args!("Skipping ingredient search string with {} UTF-8 bytes. Starts with: {:?}", text.len(), text.chars().take(80).collect::<String>()));
                continue;
            }
            if let Some(&at) = known.get(text) {
                if index.elements[at].last() != Some(&element) {
                    index.elements[at].push(element);
                }
                continue;
            }
            known.insert(text.to_owned(), index.elements.len());
            index.text.push_str(text);
            index.text.push(BETWEEN);
            index.ends.push(index.text.len());
            index.elements.push(vec![element]);
        }
        index
    }
    /// Marks everything with `word` in one of its texts.
    /// `matches`: another mod's way to find it.
    pub fn find(&self, word: &str, matches: Option<&Matches>, found: &mut [bool]) {
        if let Some(matches) = matches {
            for (text, elements) in self.text.split_terminator(BETWEEN).zip(&self.elements) {
                if matches(text, word) {
                    elements.iter().for_each(|&element| found[element as usize] = true);
                }
            }
            return;
        }
        if word.contains(BETWEEN) {
            return;
        }
        let mut from = 0;
        while let Some(at) = self.text[from..].find(word) {
            let entry = self.ends.partition_point(|&end| end <= from + at);
            for &element in &self.elements[entry] {
                found[element as usize] = true;
            }
            from = self.ends[entry];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cut(text: &str) -> Vec<(String, bool, usize, usize)> {
        tokenize(text).into_iter().map(|token| (token.text, token.exclusion, token.start, token.end)).collect()
    }
    fn word(text: &str, exclusion: bool, start: usize, end: usize) -> (String, bool, usize, usize) {
        (text.into(), exclusion, start, end)
    }

    #[test]
    fn words_are_cut_as_in_jei() {
        assert_eq!(cut(""), []);
        assert_eq!(cut("a  bc"), [word("a", false, 0, 1), word("bc", false, 3, 5)]);
        assert_eq!(cut("-a @\"b c\""), [word("a", true, 0, 2), word("@b c", false, 3, 9)]);
        assert_eq!(cut("a|b"), [word("a", false, 0, 1), word("|", false, 1, 2), word("b", false, 2, 3)]);
        assert_eq!(cut("a-b"), [word("a-b", false, 0, 3)]);
        // A quote inside a word ends it, and one without its end goes on.
        assert_eq!(cut("ab\"c d"), [word("ab", false, 0, 2), word("c", false, 3, 4), word("d", false, 5, 6)]);
        assert_eq!(cut("\"c d"), [word("c d", false, 0, 4)]);
        assert_eq!(cut("\\-a\\|b"), [word("-a|b", false, 0, 6)]);
        // Only a minus, or only quotes, is no word.
        assert_eq!(cut("- \"\" a"), [word("a", false, 5, 6)]);
    }
    #[test]
    fn a_sign_says_where_to_look() {
        let mut search = crate::config::Config::default().search;
        assert_eq!(Kind::parse("@mine", &search), Some((Kind::Mod, "mine")));
        assert_eq!(Kind::parse("@", &search), None);
        assert_eq!(Kind::parse("^red", &search), Some((Kind::Name, "^red")));
        search.color = SearchMode::RequirePrefix;
        assert_eq!(Kind::parse("^red", &search), Some((Kind::Color, "red")));
    }
    #[test]
    fn a_word_is_found_anywhere_in_a_text() {
        let index = Index::new([("iron ingot", 0), ("gold ingot", 1), (" ", 2), ("iron ingot", 3)].map(|(text, at)| (text.to_owned(), at)));
        let find = |word: &str| {
            let mut found = [false; 4];
            index.find(word, None, &mut found);
            found
        };
        assert_eq!(find("n ing"), [true, false, false, true]);
        assert_eq!(find("ingot"), [true, true, false, true]);
        assert_eq!(find("tg"), [false; 4]);
        assert_eq!(find("\0"), [false; 4]);

        // Another mod finds them by their first letters.
        let first: Matches = std::sync::Arc::new(|text, word| text.split(' ').filter_map(|part| part.chars().next()).collect::<String>() == word);
        let mut found = [false; 4];
        index.find("ii", Some(&first), &mut found);
        assert_eq!(found, [true, false, false, true]);
    }
}
