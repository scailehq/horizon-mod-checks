//! Item data as text and as JSON.
use mod_api::Tag;
use mod_api::Compound;
use mod_api::serde_json::Value;
use std::fmt::Write;

/// The data as Minecraft writes it: `{"minecraft:potion_contents":{potion:"minecraft:swiftness"}}`.
pub fn write(tag: &Tag) -> String {
    let mut out = String::new();
    put(tag, &mut out);
    out
}

fn quoted(text: &str, out: &mut String) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c < ' ' => {
                let _ = write!(out, "\\x{:02x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn list<T>(open: &str, all: &[T], out: &mut String, mut one: impl FnMut(&T, &mut String)) {
    out.push_str(open);
    for (i, value) in all.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        one(value, out);
    }
    out.push(']');
}

fn put(tag: &Tag, out: &mut String) {
    let _ = match tag {
        Tag::End => Ok(()),
        Tag::Byte(value) => write!(out, "{value}b"),
        Tag::Short(value) => write!(out, "{value}s"),
        Tag::Int(value) => write!(out, "{value}"),
        Tag::Long(value) => write!(out, "{value}L"),
        Tag::Float(bits) => write!(out, "{:?}f", f32::from_bits(*bits)),
        Tag::Double(bits) => write!(out, "{:?}d", f64::from_bits(*bits)),
        Tag::String(text) => {
            quoted(&text.to_string_lossy(), out);
            Ok(())
        }
        Tag::ByteArray(all) => {
            list("[B;", all, out, |value, out| {
                let _ = write!(out, "{}b", *value as i8);
            });
            Ok(())
        }
        Tag::IntArray(all) => {
            list("[I;", all, out, |value, out| {
                let _ = write!(out, "{value}");
            });
            Ok(())
        }
        Tag::LongArray(all) => {
            list("[L;", all, out, |value, out| {
                let _ = write!(out, "{value}L");
            });
            Ok(())
        }
        Tag::List(all) => {
            list("[", all, out, put);
            Ok(())
        }
        Tag::Compound(all) => {
            out.push('{');
            for (i, (key, value)) in all.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                let key = key.to_string_lossy();
                if !key.is_empty() && key.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') && key.chars().all(|c| c.is_ascii_alphanumeric() || "_-.+".contains(c)) {
                    out.push_str(&key);
                } else {
                    quoted(&key, out);
                }
                out.push(':');
                put(value, out);
            }
            out.push('}');
            Ok(())
        }
    };
}

/// As JSON. Numbers lose which kind they were.
pub fn to_json(tag: &Tag) -> Value {
    match tag {
        Tag::End => Value::Null,
        Tag::Byte(value) => (*value).into(),
        Tag::Short(value) => (*value).into(),
        Tag::Int(value) => (*value).into(),
        Tag::Long(value) => (*value).into(),
        Tag::Float(bits) => f64::from(f32::from_bits(*bits)).into(),
        Tag::Double(bits) => f64::from_bits(*bits).into(),
        Tag::String(text) => text.to_string_lossy().into(),
        Tag::ByteArray(all) => all.iter().map(|value| Value::from(*value as i8)).collect(),
        Tag::IntArray(all) => all.iter().map(|value| Value::from(*value)).collect(),
        Tag::LongArray(all) => all.iter().map(|value| Value::from(*value)).collect(),
        Tag::List(all) => all.iter().map(to_json).collect(),
        Tag::Compound(all) => Value::Object(all.iter().map(|(key, value)| (key.to_string_lossy(), to_json(value))).collect()),
    }
}

/// From JSON, with the smallest kind of number that fits whole numbers in an int.
pub fn from_json(value: &Value) -> Option<Tag> {
    Some(match value {
        Value::Null => return None,
        Value::Bool(on) => Tag::Byte((*on).into()),
        Value::Number(number) => match number.as_i64() {
            Some(whole) => i32::try_from(whole).map_or(Tag::Long(whole), Tag::Int),
            None => Tag::Double(number.as_f64()?.to_bits()),
        },
        Value::String(text) => Tag::String(text.as_str().into()),
        Value::Array(all) => Tag::List(all.iter().filter_map(from_json).collect()),
        Value::Object(all) => Tag::Compound(all.iter().filter_map(|(key, value)| Some((key.as_str().into(), from_json(value)?))).collect::<Compound>()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn written_as_minecraft_does() {
        let tag = Tag::compound([("minecraft:potion_contents", Tag::compound([("potion", Tag::String("a\"b\\".into()))])), ("n", Tag::List(vec![Tag::Byte(1), Tag::Long(-3)]))]);
        assert_eq!(write(&tag), r#"{"minecraft:potion_contents":{potion:"a\"b\\"},n:[1b,-3L]}"#);
    }
}
