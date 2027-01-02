//! Names of things, `Identifier` and `Codecs`.

pub const ID: &str = "modonomicon";

/// `Modonomicon.loc`.
pub fn own(path: &str) -> String {
    format!("{ID}:{path}")
}

/// `Identifier.parse`: without a namespace it is the game's own.
pub fn parse(text: &str) -> Result<String, String> {
    let (space, path) = match text.split_once(':') {
        Some(("", path)) => ("minecraft", path),
        Some(parts) => parts,
        None => ("minecraft", text),
    };
    let common = |sign: char| matches!(sign, 'a'..='z' | '0'..='9' | '_' | '-' | '.');
    if !space.chars().all(common) {
        return Err(format!("Non [a-z0-9_.-] character in namespace of location: {space}:{path}"));
    }
    if !path.chars().all(|sign| common(sign) || sign == '/') {
        return Err(format!("Non [a-z0-9/._-] character in path of location: {space}:{path}"));
    }
    Ok(format!("{space}:{path}"))
}

/// `Codecs.parseStrictIdentifier`: the namespace has to be there.
pub fn strict(text: &str) -> Result<String, String> {
    if !text.contains(':') {
        return Err(format!("Expected fully qualified identifier, got '{text}'"));
    }
    parse(text).map_err(|_| format!("Invalid identifier '{text}'"))
}

pub fn namespace(id: &str) -> &str {
    id.split_once(':').map_or("minecraft", |parts| parts.0)
}

pub fn path(id: &str) -> &str {
    id.split_once(':').map_or(id, |parts| parts.1)
}

/// `Identifier.compareTo`: the path comes first.
pub fn compare(a: &str, b: &str) -> std::cmp::Ordering {
    (path(a), namespace(a)).cmp(&(path(b), namespace(b)))
}

/// `Util.makeDescriptionId`.
pub fn description(kind: &str, id: &str) -> String {
    format!("{kind}.{}.{}", namespace(id), path(id).replace('/', "."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_read_as_in_java() {
        assert_eq!(parse("stone").as_deref(), Ok("minecraft:stone"));
        assert_eq!(parse(":stone").as_deref(), Ok("minecraft:stone"));
        assert_eq!(parse("a:b/c.png").as_deref(), Ok("a:b/c.png"));
        assert!(parse("a:B").is_err() && parse("A:b").is_err() && parse("a:b:c").is_err());
        assert!(strict("stone").is_err());
        assert_eq!(description("entity", "a:b/c"), "entity.a.b.c");
    }
}
