//! Reads settings as `GsonHelper` and Mojang's codecs do.
use crate::ids;
pub use serde_json::Value;

pub type Result<T> = std::result::Result<T, String>;
pub type Object = serde_json::Map<String, Value>;

static EMPTY: std::sync::LazyLock<Object> = std::sync::LazyLock::new(Object::new);

/// Not an object? Then it has nothing in it.
pub fn object(value: &Value) -> &Object {
    value.as_object().unwrap_or(&EMPTY)
}

fn wrong<T>(name: &str, wanted: &str, value: Option<&Value>) -> Result<T> {
    Err(match value {
        Some(value) => format!("Expected {name} to be {wanted}, was {value}"),
        None => format!("Missing {name}, expected to find {wanted}"),
    })
}

/// How a value is read. `T::read` is what the original does with one that is there.
pub trait Read: Sized {
    fn read(name: &str, value: &Value) -> Result<Self>;
}

impl Read for String {
    fn read(name: &str, value: &Value) -> Result<String> {
        match value {
            Value::String(text) => Ok(text.clone()),
            Value::Number(number) => Ok(number.to_string()),
            Value::Bool(yes) => Ok(yes.to_string()),
            _ => wrong(name, "a string", Some(value)),
        }
    }
}

impl Read for bool {
    fn read(name: &str, value: &Value) -> Result<bool> {
        match value {
            Value::Bool(yes) => Ok(*yes),
            Value::String(text) => Ok(text.eq_ignore_ascii_case("true")),
            Value::Number(_) => Ok(false),
            _ => wrong(name, "a Boolean", Some(value)),
        }
    }
}

impl Read for i32 {
    fn read(name: &str, value: &Value) -> Result<i32> {
        match value.as_i64() {
            // `Number.intValue` keeps the lowest bits: a colour may be written as a big number.
            Some(number) => Ok(number as i32),
            None => value.as_f64().map_or_else(|| wrong(name, "a Int", Some(value)), |number| Ok(number as i32)),
        }
    }
}

impl Read for f32 {
    fn read(name: &str, value: &Value) -> Result<f32> {
        value.as_f64().map_or_else(|| wrong(name, "a Float", Some(value)), |number| Ok(number as f32))
    }
}

/// A name that may leave the game's own namespace out.
pub struct Id(pub String);
impl Read for Id {
    fn read(name: &str, value: &Value) -> Result<Id> {
        ids::parse(&String::read(name, value)?).map(Id)
    }
}

/// A name with its namespace.
pub struct Strict(pub String);
impl Read for Strict {
    fn read(name: &str, value: &Value) -> Result<Strict> {
        ids::strict(&String::read(name, value)?).map(Strict)
    }
}

pub fn need<T: Read>(json: &Object, name: &str) -> Result<T> {
    json.get(name).map_or_else(|| wrong(name, "a value", None), |value| T::read(name, value))
}

pub fn maybe<T: Read>(json: &Object, name: &str) -> Result<Option<T>> {
    json.get(name).map(|value| T::read(name, value)).transpose()
}

pub fn or<T: Read>(json: &Object, name: &str, other: T) -> Result<T> {
    Ok(maybe(json, name)?.unwrap_or(other))
}

pub fn id(json: &Object, name: &str) -> Result<String> {
    need::<Id>(json, name).map(|id| id.0)
}

pub fn id_or(json: &Object, name: &str, other: &str) -> Result<String> {
    Ok(maybe::<Id>(json, name)?.map_or_else(|| other.to_owned(), |id| id.0))
}

pub fn maybe_id(json: &Object, name: &str) -> Result<Option<String>> {
    Ok(maybe::<Id>(json, name)?.map(|id| id.0))
}

pub fn strict(json: &Object, name: &str) -> Result<String> {
    need::<Strict>(json, name).map(|id| id.0)
}

pub fn maybe_strict(json: &Object, name: &str) -> Result<Option<String>> {
    Ok(maybe::<Strict>(json, name)?.map(|id| id.0))
}

pub fn need_object<'a>(json: &'a Object, name: &str) -> Result<&'a Object> {
    match json.get(name) {
        Some(Value::Object(object)) => Ok(object),
        other => wrong(name, "a JsonObject", other),
    }
}

/// A list, or nothing when it isn't there.
pub fn list<'a>(json: &'a Object, name: &str) -> Result<&'a [Value]> {
    match json.get(name) {
        None => Ok(&[]),
        Some(Value::Array(list)) => Ok(list),
        other => wrong(name, "a JsonArray", other),
    }
}

/// Names that stand for one of a few things.
macro_rules! names {
    ($(#[$note:meta])* $name:ident { $($(#[$inner:meta])* $case:ident = $text:literal),+ $(,)? }) => {
        $(#[$note])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $name { $($(#[$inner])* $case),+ }
        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$case),+];
            pub fn name(self) -> &'static str {
                match self { $($name::$case => $text),+ }
            }
            pub fn by_name(name: &str) -> Option<$name> {
                Self::ALL.iter().copied().find(|one| one.name() == name)
            }
        }
        impl $crate::json::Read for $name {
            fn read(name: &str, value: &$crate::json::Value) -> $crate::json::Result<$name> {
                let text = String::read(name, value)?;
                $name::by_name(&text).ok_or_else(|| format!("Unknown element name:{text} for {name}"))
            }
        }
    };
}
pub(crate) use names;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn numbers_and_words() {
        let value = json!({"color": 4278190080u32, "size": 2.9, "yes": "TRUE", "name": 7});
        let json = object(&value);
        assert_eq!(need::<i32>(json, "color"), Ok(0xFF00_0000u32 as i32));
        assert_eq!(need::<i32>(json, "size"), Ok(2));
        assert_eq!(need::<bool>(json, "yes"), Ok(true));
        assert_eq!(need::<String>(json, "name").as_deref(), Ok("7"));
        assert!(need::<i32>(json, "none").is_err());
        assert_eq!(or(json, "none", 5), Ok(5));
    }
}
