//! `URI.create`: whether Java takes an address, and what it says when it doesn't.

type Result<T> = std::result::Result<T, String>;

const NAME: &str = "_-!.~'()*";

/// The signs of an address, and which one Java would call it.
struct Reader<'a> {
    text: &'a str,
    letters: Vec<char>,
}

impl Reader<'_> {
    fn wrong<T>(&self, what: &str, at: usize) -> Result<T> {
        // Java counts a rare sign as two.
        let at: usize = self.letters[..at].iter().map(|letter| letter.len_utf16()).sum();
        Err(format!("{what} at index {at}: {}", self.text))
    }

    fn is(&self, at: usize, letter: char) -> bool {
        self.letters.get(at) == Some(&letter)
    }

    /// The first of `stops` from `from` on, or the end.
    fn find(&self, from: usize, to: usize, stops: &str) -> usize {
        (from..to).find(|at| stops.contains(self.letters[*at])).unwrap_or(to)
    }

    /// How far the signs go that are allowed: letters, numbers, `more` and, with `escaped`, `%20` and every other language.
    fn scan(&self, from: usize, to: usize, more: &str, escaped: bool) -> Result<usize> {
        let mut at = from;
        while at < to {
            let letter = self.letters[at];
            if letter.is_ascii_alphanumeric() || more.contains(letter) {
                at += 1;
            } else if escaped && letter == '%' {
                if at + 3 > to || !self.letters[at + 1..at + 3].iter().all(char::is_ascii_hexdigit) {
                    return self.wrong("Malformed escape pair", at);
                }
                at += 3;
            } else if escaped && letter > '\u{80}' && !letter.is_whitespace() && !letter.is_control() {
                at += 1;
            } else {
                break;
            }
        }
        Ok(at)
    }

    fn all(&self, from: usize, to: usize, more: &str, what: &str) -> Result<()> {
        let at = self.scan(from, to, &format!("{NAME}{more}"), true)?;
        if at < to { self.wrong(&format!("Illegal character in {what}"), at) } else { Ok(()) }
    }

    fn whole(&self) -> Result<()> {
        let end = self.letters.len();
        let colon = self.find(0, end, "/?#:");
        let mut at = 0;
        if self.is(colon, ':') {
            if colon == 0 {
                return self.wrong("Expected scheme name", 0);
            }
            if !self.letters[0].is_ascii_alphabetic() {
                return self.wrong("Illegal character in scheme name", 0);
            }
            let bad = self.scan(1, colon, "+-.", false)?;
            if bad < colon {
                return self.wrong("Illegal character in scheme name", bad);
            }
            at = colon + 1;
        }
        if at > 0 && !self.is(at, '/') {
            let hash = self.find(at, end, "#");
            if hash <= at {
                return self.wrong("Expected scheme-specific part", at);
            }
            self.all(at, hash, ANY, "opaque part")?;
            at = hash;
        } else {
            at = self.tree(at, end)?;
        }
        if at < end { self.all(at + 1, end, ANY, "fragment") } else { Ok(()) }
    }

    /// `parseHierarchical`
    fn tree(&self, from: usize, end: usize) -> Result<usize> {
        let mut at = from;
        if self.is(at, '/') && self.is(at + 1, '/') {
            at += 2;
            let to = self.find(at, end, "/?#");
            if to > at {
                self.authority(at, to)?;
            } else if to == end {
                return self.wrong("Expected authority", at);
            }
            at = to;
        }
        let to = self.find(at, end, "?#");
        self.all(at, to, ":@&=+$,;/", "path")?;
        if !self.is(to, '?') {
            return Ok(to);
        }
        let hash = self.find(to + 1, end, "#");
        self.all(to + 1, hash, ANY, "query")?;
        Ok(hash)
    }

    fn authority(&self, from: usize, to: usize) -> Result<()> {
        // Without square brackets a name that is no server may be anything.
        let named = self.scan(from, to, &format!("{NAME}$,;:@&=+"), true)?;
        if named == to {
            return Ok(());
        }
        let server = format!("{NAME};:&=+$,.@[]{}", if self.is(from, ']') { "" } else { "%" });
        if self.scan(from, to, &server, true)? < to {
            return self.wrong("Illegal character in authority", named);
        }
        self.server(from, to)
    }

    /// `parseServer`, of one with a square bracket in it.
    fn server(&self, from: usize, to: usize) -> Result<()> {
        let mut at = from;
        let user = self.find(at, to, "@");
        if user < to {
            self.all(at, user, ";:&=+$,", "user info")?;
            at = user + 1;
        }
        if self.is(at, '[') {
            let close = self.find(at + 1, to, "]");
            if close == at + 1 || close == to {
                return self.wrong("Expected closing bracket for IPv6 address", close);
            }
            let inside: String = self.letters[at + 1..close].iter().collect();
            let (number, scope) = inside.split_once('%').map_or((&*inside, None), |(number, scope)| (number, Some(scope)));
            if number.parse::<std::net::Ipv6Addr>().is_err() {
                let short = !number.contains("::") && number.split(':').all(|part| u16::from_str_radix(part, 16).is_ok());
                return self.wrong(if short { "IPv6 address too short" } else { "Malformed IPv6 address" }, at + 1);
            }
            if scope == Some("") {
                return Err(format!("scope id expected: {}", self.text));
            }
            at = close + 1;
        } else {
            at = self.host(at, to)?;
        }
        if self.is(at, ':') {
            at += 1;
            if let Some(bad) = (at..to).find(|at| !self.letters[*at].is_ascii_digit()) {
                return self.wrong("Illegal character in port number", bad);
            }
            let port: String = self.letters[at..to].iter().collect();
            if !port.is_empty() && port.parse::<i32>().is_err() {
                return self.wrong("Malformed port number", at);
            }
            at = to;
        }
        if at < to { self.wrong("Expected port number", at) } else { Ok(()) }
    }

    /// `parseHostname`
    fn host(&self, from: usize, to: usize) -> Result<usize> {
        let (mut at, mut last) = (from, None);
        while at < to {
            let word = self.scan(at, to, "", false)?;
            if word <= at {
                break;
            }
            last = Some(at);
            at = self.scan(word, to, "-", false)?;
            if self.letters[at - 1] == '-' {
                return self.wrong("Illegal character in hostname", at - 1);
            }
            if !self.is(at, '.') {
                break;
            }
            at += 1;
        }
        if at < to && !self.is(at, ':') {
            return self.wrong("Illegal character in hostname", at);
        }
        match last {
            None => self.wrong("Expected hostname", from),
            Some(last) if last > from && !self.letters[last].is_ascii_alphabetic() => self.wrong("Illegal character in hostname", last),
            Some(_) => Ok(at),
        }
    }
}

/// In the parts where also square brackets may be.
const ANY: &str = ";/?:@&=+$,[]";

pub fn check(text: &str) -> Result<()> {
    Reader { text, letters: text.chars().collect() }.whole()
}

#[cfg(test)]
mod tests {
    use super::check;

    /// What `URI.create` of Java 21 says, asked with `tools/tries/modonomicon-beside-java/Uri.java`.
    #[test]
    fn an_address_is_wrong_where_java_says_so() {
        for line in include_str!("uris.txt").lines() {
            let (text, says) = line.split_once('\t').unwrap();
            let ours = check(text).err().unwrap_or_default();
            assert_eq!(ours, says, "{text}");
        }
    }
}
