//! What a settings file can hold for one setting: a word, a text, or a list of them.
use std::fmt::Write;

/// A value as the file has it.
#[derive(Clone, Debug, PartialEq)]
pub enum Raw {
    /// A word, a number or a text.
    Text(String),
    /// A list.
    List(Vec<Raw>),
}

impl Raw {
    /// Its text, when it is one.
    pub fn text(&self) -> Option<&str> {
        match self {
            Raw::Text(text) => Some(text),
            Raw::List(_) => None,
        }
    }

    /// `ConfigFileValueCodec.serialize`.
    pub fn write(&self) -> String {
        match self {
            Raw::Text(text) if !text.is_empty() && text.chars().all(|c| c.is_ascii_alphanumeric() || "_.:+/-".contains(c)) => text.clone(),
            _ => {
                let mut out = String::new();
                self.json(&mut out);
                out
            }
        }
    }

    fn json(&self, out: &mut String) {
        match self {
            Raw::Text(text) => {
                // Gson writes these two as numbers, because browsers can't read them.
                let quoted = mod_api::serde_json::Value::from(text.as_str()).to_string();
                let _ = write!(out, "{}", quoted.replace('\u{2028}', "\\u2028").replace('\u{2029}', "\\u2029"));
            }
            Raw::List(all) => {
                out.push('[');
                for (i, value) in all.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    value.json(out);
                }
                out.push(']');
            }
        }
    }

    /// `ConfigFileValueCodec.deserialize`.
    pub fn read(text: &str) -> Result<Raw, String> {
        let text = text.trim();
        if text.is_empty() {
            return Err("Empty values must be written as a JSON string.".into());
        }
        if !text.starts_with(['"', '[']) {
            if text.chars().any(|c| (c < ' ' && c != '\t') || c == '\u{7f}') {
                return Err("Unquoted values may not contain control characters.".into());
            }
            return Ok(Raw::Text(text.into()));
        }
        let value: mod_api::serde_json::Value = mod_api::serde_json::from_str(text).map_err(|error| format!("Invalid JSON value: {error}"))?;
        Self::from_json(&value, 0)
    }

    fn from_json(value: &mod_api::serde_json::Value, depth: usize) -> Result<Raw, String> {
        Ok(match value {
            mod_api::serde_json::Value::String(text) => Raw::Text(text.clone()),
            mod_api::serde_json::Value::Bool(on) => Raw::Text(on.to_string()),
            mod_api::serde_json::Value::Number(number) => Raw::Text(number.to_string()),
            mod_api::serde_json::Value::Array(all) if depth < 32 => Raw::List(all.iter().map(|value| Self::from_json(value, depth + 1)).collect::<Result<_, _>>()?),
            mod_api::serde_json::Value::Array(_) => return Err("Arrays may not be nested more than 32 levels.".into()),
            _ => return Err("Expected a JSON string, boolean, number, or array.".into()),
        })
    }
}

/// What a value read turned out to be: the value when it can be used, and what was wrong with it.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading<T> {
    /// The value.
    pub value: Option<T>,
    /// What was wrong.
    pub wrong: Vec<String>,
}

impl<T> Reading<T> {
    /// A right value.
    pub fn right(value: T) -> Self {
        Self { value: Some(value), wrong: Vec::new() }
    }
    /// One that can't be used.
    pub fn wrong(why: impl Into<String>) -> Self {
        Self { value: None, wrong: vec![why.into()] }
    }
}

/// What kind of value a setting is.
pub trait Kind: Clone + PartialEq + Send + Sync + Sized + 'static {
    /// Reads it. `range` is for whole numbers.
    fn read(raw: &Raw, range: (i32, i32)) -> Reading<Self>;
    /// Writes it.
    fn write(&self) -> Raw;
    /// `getValidValuesDescription`.
    fn valid(range: (i32, i32)) -> String;
    /// The same where it is about a list of them.
    fn valid_in_list(range: (i32, i32)) -> String {
        Self::valid(range)
    }
    /// Every value, when there are few.
    fn choices(range: (i32, i32)) -> Vec<Raw>;
}

impl Kind for bool {
    fn read(raw: &Raw, _: (i32, i32)) -> Reading<Self> {
        match raw.text().map(str::trim) {
            Some(text) if text.eq_ignore_ascii_case("true") => Reading::right(true),
            Some(text) if text.eq_ignore_ascii_case("false") => Reading::right(false),
            Some(_) => Reading::wrong("string must be 'true' or 'false'"),
            None => Reading::wrong("Expected a scalar config value."),
        }
    }
    fn write(&self) -> Raw {
        Raw::Text(self.to_string())
    }
    fn valid(_: (i32, i32)) -> String {
        "[true, false]".into()
    }
    fn choices(_: (i32, i32)) -> Vec<Raw> {
        vec![true.write(), false.write()]
    }
}

impl Kind for i32 {
    fn read(raw: &Raw, (min, max): (i32, i32)) -> Reading<Self> {
        let Some(text) = raw.text().map(str::trim) else { return Reading::wrong("Expected a scalar config value.") };
        match text.parse::<i32>() {
            Ok(value) if (min..=max).contains(&value) => Reading::right(value),
            Ok(_) => Reading::wrong(format!("Invalid integer. Must be: {}", Self::valid((min, max)))),
            Err(_) => Reading::wrong(format!("Unable to parse int: '{text}' with error:\nFor input string: \"{text}\"")),
        }
    }
    fn write(&self) -> Raw {
        Raw::Text(self.to_string())
    }
    fn valid(range: (i32, i32)) -> String {
        match range {
            (i32::MIN, i32::MAX) => "Any integer".into(),
            (min, i32::MAX) => format!("Any integer greater than or equal to {min}"),
            (min, max) => format!("An integer in the range [{min}, {max}] (inclusive)"),
        }
    }
    fn choices((min, max): (i32, i32)) -> Vec<Raw> {
        if (max as i64) - (min as i64) + 1 < 20 { (min..=max).map(|value| value.write()).collect() } else { Vec::new() }
    }
}

impl<T: Kind> Kind for Vec<T> {
    fn read(raw: &Raw, range: (i32, i32)) -> Reading<Self> {
        let Raw::List(all) = raw else { return Reading::wrong("Expected a structured array.") };
        let mut out = Reading::right(Vec::new());
        for (i, raw) in all.iter().enumerate() {
            let one = T::read(raw, range);
            out.wrong.extend(one.wrong.into_iter().map(|why| format!("Array element {i}: {why}")));
            if let (Some(all), Some(value)) = (&mut out.value, one.value) {
                all.push(value);
            }
        }
        if !out.wrong.is_empty() && out.value.as_ref().is_some_and(Vec::is_empty) {
            out.value = None;
        }
        out
    }
    fn write(&self) -> Raw {
        Raw::List(self.iter().map(Kind::write).collect())
    }
    fn valid(range: (i32, i32)) -> String {
        format!("A bracketed list containing values of:\n{0}\nList requirements:\nA list containing values of:\n{0}", T::valid_in_list(range))
    }
    fn choices(_: (i32, i32)) -> Vec<Raw> {
        Vec::new()
    }
}

/// Makes the names in a settings file for each value of an enum. `else` reads what an older JEI wrote.
macro_rules! names {
    ($type:ty { $($value:ident = $name:literal),* $(,)? } $(else $old:expr)?) => {
        impl $crate::config::value::Kind for $type {
            fn read(raw: &$crate::config::value::Raw, _: (i32, i32)) -> $crate::config::value::Reading<Self> {
                let Some(text) = raw.text().map(str::trim) else {
                    return $crate::config::value::Reading::wrong("Expected a scalar config value.");
                };
                $(if text == $name { return $crate::config::value::Reading::right(Self::$value); })*
                $(let old: fn(&str) -> Option<Self> = $old;
                if let Some(value) = old(text) { return $crate::config::value::Reading::right(value); })?
                $crate::config::value::Reading::wrong(format!("Invalid enum name. Must be: {}", Self::valid((0, 0))))
            }
            fn write(&self) -> $crate::config::value::Raw {
                $crate::config::value::Raw::Text(match self { $(Self::$value => $name,)* }.into())
            }
            fn valid(range: (i32, i32)) -> String {
                let list = Self::valid_in_list(range);
                let had_other_names: &[bool] = &[$({ let _: fn(&str) -> Option<Self> = $old; true })?];
                // In the original only the ones that also read an older file's names go without brackets.
                if had_other_names.is_empty() { list } else { list[1..list.len() - 1].into() }
            }
            fn valid_in_list(_: (i32, i32)) -> String {
                let all: &[&str] = &[$($name),*];
                format!("[{}]", all.join(", "))
            }
            fn choices(_: (i32, i32)) -> Vec<$crate::config::value::Raw> {
                vec![$(Self::$value.write()),*]
            }
        }
    };
}
pub(crate) use names;

/// A list as an older JEI wrote it: `[A, B]`, `A, B`, or true and false for all and none.
pub fn old_list<T: Kind>(raw: &Raw) -> Option<Vec<T>> {
    let text = raw.text()?.trim();
    if text.trim_matches('"').eq_ignore_ascii_case("true") {
        return Some(T::choices((0, 0)).iter().filter_map(|raw| T::read(raw, (0, 0)).value).collect());
    }
    if text.trim_matches('"').eq_ignore_ascii_case("false") {
        return Some(Vec::new());
    }
    let text = match text.strip_prefix('[') {
        Some(rest) => rest.strip_suffix(']')?,
        None => text,
    };
    let names: Vec<_> = text.split(',').map(str::trim).filter(|name| !name.is_empty()).collect();
    let all: Vec<_> = names.iter().filter_map(|name| T::read(&Raw::Text((*name).into()), (0, 0)).value).collect();
    (names.is_empty() || !all.is_empty()).then_some(all)
}
