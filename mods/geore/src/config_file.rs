//! Settings files as NeoForge keeps them: a file somebody wrote wrongly is put right in the same
//! way, after a copy of it is saved beside it. The same file is in every mod that has settings.
use std::io::Write as _;

use mod_api::{ConfigFileError, ConfigPath};
use toml_edit::{DocumentMut, Item, RawString, Table, Value};

/// What a setting's value is worth.
pub enum Verdict {
    Right,
    /// Not one of the values it can have: the default takes its place.
    Useless,
    Instead(Value),
}

/// A file as the game should use it.
pub struct Checked {
    entries: Vec<Entry>,
    /// The text to have in the file. When `right`, it is what was there.
    pub text: String,
    pub right: bool,
}

#[derive(Clone)]
struct Entry {
    key: String,
    /// The lines above it, without their `#`.
    comment: Vec<String>,
    node: Node,
}

#[derive(Clone)]
enum Node {
    Value(Value),
    Table(Vec<Entry>),
}

impl Checked {
    /// The value of a setting, such as `General.speed`.
    pub fn get(&self, path: &str) -> Option<&Value> {
        let mut entries = &self.entries;
        let mut names = path.split('.');
        loop {
            let name = names.next()?;
            match &entries.iter().find(|entry| entry.key == name)?.node {
                Node::Value(value) => return names.next().is_none().then_some(value),
                Node::Table(inner) => entries = inner,
            }
        }
    }

    /// Changes a setting the file has, and the text with it.
    pub fn set(&mut self, path: &str, value: impl Into<Value>) {
        let mut entries = &mut self.entries;
        for name in path.split('.') {
            match entries.iter_mut().find(|entry| entry.key == name) {
                Some(Entry { node: Node::Table(inner), .. }) => entries = inner,
                Some(Entry { node, .. }) => {
                    *node = Node::Value(value.into());
                    break;
                }
                None => return,
            }
        }
        self.text = write(&self.entries);
    }
}

/// Reads a settings file. `default` is the file as the original writes it the first time, and
/// `judge` gets each setting it has, with the value found for it. Settings and notes the original
/// doesn't have go, missing ones come at the end, and a file that can't be read becomes the default.
pub fn check(default: &str, text: &str, judge: impl Fn(&str, &Value) -> Verdict) -> Checked {
    let template = read(default).expect("the default file is right");
    let mut right = true;
    let entries = match read(text) {
        Some(found) => compare(&template, found, "", &judge, &mut right),
        None => {
            right = false;
            template
        }
    };
    // Java's reader wants the line of the last setting finished.
    let mut lines = text.split_inclusive('\n').rev();
    let last = lines.find(|line| !line.trim().is_empty() && !line.trim_start().starts_with('#'));
    right &= last.is_some_and(|line| line.ends_with('\n'));
    let text = if right { text.to_owned() } else { write(&entries) };
    Checked { entries, text, right }
}

fn compare(
    template: &[Entry],
    found: Vec<Entry>,
    path: &str,
    judge: &impl Fn(&str, &Value) -> Verdict,
    right: &mut bool,
) -> Vec<Entry> {
    let mut entries = Vec::with_capacity(template.len());
    for Entry { key, comment, node } in found {
        let Some(wanted) = template.iter().find(|entry| entry.key == key) else {
            *right = false;
            continue;
        };
        let path = if path.is_empty() { key.clone() } else { format!("{path}.{key}") };
        *right &= comment == wanted.comment;
        let node = match (&wanted.node, node) {
            (Node::Table(template), Node::Table(found)) => {
                Node::Table(compare(template, found, &path, judge, right))
            }
            (Node::Value(default), Node::Value(value)) => match judge(&path, &value) {
                Verdict::Right => Node::Value(value),
                Verdict::Useless => {
                    *right = false;
                    Node::Value(default.clone())
                }
                Verdict::Instead(value) => {
                    *right = false;
                    Node::Value(value)
                }
            },
            (wanted, _) => {
                *right = false;
                wanted.clone()
            }
        };
        entries.push(Entry { key, comment: wanted.comment.clone(), node });
    }
    for wanted in template {
        if !entries.iter().any(|entry| entry.key == wanted.key) {
            *right = false;
            entries.push(wanted.clone());
        }
    }
    entries
}

fn read(text: &str) -> Option<Vec<Entry>> {
    // Java's reader doesn't know the invisible mark some editors put first.
    if text.starts_with('\u{feff}') {
        return None;
    }
    Some(entries(text.parse::<DocumentMut>().ok()?.as_table()))
}

fn entries(table: &Table) -> Vec<Entry> {
    let of = |(name, _): (&str, &Item)| {
        let (key, item) = table.get_key_value(name)?;
        let above = key.leaf_decor().prefix();
        let (comment, node) = match item {
            Item::Value(Value::InlineTable(inner)) => {
                let node = Node::Table(entries(&inner.clone().into_table()));
                (comment([above, inner.decor().suffix()]), node)
            }
            Item::Value(value) => {
                (comment([above, value.decor().suffix()]), Node::Value(value.clone()))
            }
            Item::Table(inner) => {
                let decor = inner.decor();
                (comment([decor.prefix(), decor.suffix()]), Node::Table(entries(inner)))
            }
            // The original has no lists of tables.
            Item::ArrayOfTables(_) | Item::None => return None,
        };
        Some(Entry { key: name.to_owned(), comment, node })
    };
    table.iter().filter_map(of).collect()
}

fn comment(parts: [Option<&RawString>; 2]) -> Vec<String> {
    let lines = parts.into_iter().flatten().filter_map(RawString::as_str).flat_map(str::lines);
    lines.filter_map(|line| Some(line.trim_start().strip_prefix('#')?.to_owned())).collect()
}

/// The text as Java writes it.
fn write(entries: &[Entry]) -> String {
    let mut text = String::new();
    write_table(entries, "", &mut text);
    text
}

fn write_table(entries: &[Entry], path: &str, text: &mut String) {
    let indent = "\t".repeat(if path.is_empty() { 0 } else { path.split('.').count() });
    let notes = |entry: &Entry, text: &mut String| {
        for line in &entry.comment {
            *text += &format!("{indent}#{line}\n");
        }
    };
    for entry in entries {
        if let Node::Value(value) = &entry.node {
            notes(entry, text);
            *text += &format!("{indent}{} = {}\n", entry.key, written(value));
        }
    }
    for entry in entries {
        if let Node::Table(inner) = &entry.node {
            if !text.is_empty() {
                text.push('\n');
            }
            notes(entry, text);
            let path = if path.is_empty() { entry.key.clone() } else { format!("{path}.{}", entry.key) };
            *text += &format!("{indent}[{path}]\n");
            write_table(inner, &path, text);
        }
    }
}

fn written(value: &Value) -> String {
    match value {
        Value::Boolean(on) => on.value().to_string(),
        Value::Integer(number) => number.value().to_string(),
        Value::Float(number) if number.value().is_nan() => "nan".to_owned(),
        Value::Float(number) => format!("{:?}", number.value()),
        other => other.clone().decorated("", "").to_string(),
    }
}

/// Where a mod's settings files are.
pub trait Folder {
    fn read(&self, name: &str) -> Option<Vec<u8>>;
    fn write(&self, name: &str, bytes: &[u8]);
    fn delete(&self, name: &str);
}

/// The game's config folder.
pub struct Shared<'a> {
    pub mod_id: &'a str,
    pub files: &'a dyn mod_api::ConfigFiles,
}

impl Shared<'_> {
    /// The files the game lets a mod reach are its own, by their names.
    fn with(&self, name: &str, act: impl FnOnce(&ConfigPath) -> Result<(), ConfigFileError>) {
        if let Err(error) = ConfigPath::new(name).and_then(|path| act(&path)) {
            // `eprintln!` stops the game when nobody reads its messages any more.
            let _ = writeln!(std::io::stderr(), "[{}] couldn't change {name}: {error}", self.mod_id);
        }
    }
}

impl Folder for Shared<'_> {
    fn read(&self, name: &str) -> Option<Vec<u8>> {
        self.files.read(&ConfigPath::new(name).ok()?).ok()
    }
    fn write(&self, name: &str, bytes: &[u8]) {
        self.with(name, |path| self.files.write(path, bytes));
    }
    fn delete(&self, name: &str) {
        self.with(name, |path| self.files.delete(path));
    }
}

/// Puts a file right in its folder, when it has to be. The game reads a changed file again.
pub fn put_right(folder: &dyn Folder, mod_id: &str, name: &str, text: &str, checked: &Checked) {
    if checked.right {
        return;
    }
    // `eprintln!` stops the game when nobody reads its messages any more.
    let _ = writeln!(std::io::stderr(), "[{mod_id}] {name} is not correct. Correcting");
    back_up(folder, name, text);
    if checked.text != text {
        folder.write(name, checked.text.as_bytes());
    }
}

/// Keeps a copy of a file about to be put right, as `name-1.toml.bak`. The older copies move one
/// number up, and there are at most five.
fn back_up(folder: &dyn Folder, name: &str, text: &str) {
    let copy = |number: u32| format!("{}-{number}.toml.bak", name.trim_end_matches(".toml"));
    if folder.read(&copy(5)).is_some() {
        folder.delete(&copy(5));
    }
    for number in (1..5).rev() {
        if let Some(bytes) = folder.read(&copy(number)) {
            folder.write(&copy(number + 1), &bytes);
            folder.delete(&copy(number));
        }
    }
    folder.write(&copy(1), text.as_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    const DEFAULT: &str = "\
#The lamp
[Lamp]
\t#How bright
\t# Range: 0 ~ 9
\tlight = 3
\ton = true

#Everything else
[Rest]

\t#Names
\t[Rest.Names]
\t\tfirst = 1.0
";

    fn small(path: &str, value: &Value) -> Verdict {
        match (path, value.as_integer()) {
            ("Lamp.light", Some(0..=9)) => Verdict::Right,
            ("Lamp.light", Some(_)) => Verdict::Instead(9.into()),
            ("Lamp.light", None) => Verdict::Useless,
            _ => Verdict::Right,
        }
    }
    fn after(text: &str) -> String {
        check(DEFAULT, text, small).text
    }

    #[test]
    fn a_right_file_stays_as_it_is() {
        for text in [
            DEFAULT.to_owned(),
            DEFAULT.replace('\t', " ").replace("light = 3", "light=0x5") + "\n\n#end",
            DEFAULT.replace('\n', "\r\n"),
        ] {
            let checked = check(DEFAULT, &text, small);
            assert!(checked.right, "{text}");
            assert_eq!(checked.text, text);
        }
    }

    #[test]
    fn a_wrong_file_is_written_anew() {
        for text in [
            "",
            "Lamp = 3\n",
            "light = = 3\n",
            DEFAULT.trim_end(),
            &format!("\u{feff}{DEFAULT}"),
            &format!("#mine\n{DEFAULT}"),
            &DEFAULT.replace("light = 3", "light = 'x'"),
            &DEFAULT.replace("on = true", "on = true # yes"),
            &DEFAULT.replace("on = true", "on = true\n\toff = 1"),
            &DEFAULT.replace("[Rest]", "[Rest] # x"),
        ] {
            assert!(!check(DEFAULT, text, small).right, "{text}");
            assert_eq!(after(text), DEFAULT, "{text}");
        }
        let changed = after("Lamp = { light = 5_0, on = false }\n[Rest.Names]\nfirst = 3e0");
        let wanted = DEFAULT.replace("= 3\n", "= 9\n").replace("true", "false");
        assert_eq!(changed, wanted.replace("1.0", "3.0"));
    }

    #[test]
    fn what_is_found_keeps_its_place_and_what_is_missing_comes_last() {
        let text = after("[Rest.Names]\nfirst = 2.0\n[Lamp]\non = false\n");
        let wanted = "\
#Everything else
[Rest]

\t#Names
\t[Rest.Names]
\t\tfirst = 2.0

#The lamp
[Lamp]
\ton = false
\t#How bright
\t# Range: 0 ~ 9
\tlight = 3
";
        assert_eq!(text, wanted);
    }

    #[test]
    fn one_setting_changes_and_the_others_stay() {
        let mut checked = check(DEFAULT, DEFAULT, small);
        checked.set("Rest.Names.first", 2.5);
        checked.set("Rest.Nobody", 1);
        assert_eq!(checked.text, DEFAULT.replace("1.0", "2.5"));
        assert_eq!(checked.get("Rest.Names.first").unwrap().as_float(), Some(2.5));
        assert!(checked.get("Rest.Names").is_none() && checked.get("Lamp.light.x").is_none());
    }

    #[test]
    fn five_older_copies_stay() {
        #[derive(Default)]
        struct Files(RefCell<BTreeMap<String, String>>);
        impl Folder for Files {
            fn read(&self, name: &str) -> Option<Vec<u8>> {
                Some(self.0.borrow().get(name)?.clone().into_bytes())
            }
            fn write(&self, name: &str, bytes: &[u8]) {
                let text = String::from_utf8(bytes.to_vec()).unwrap();
                self.0.borrow_mut().insert(name.to_owned(), text);
            }
            fn delete(&self, name: &str) {
                self.0.borrow_mut().remove(name).unwrap();
            }
        }
        let files = Files::default();
        for text in ["a", "b", "c", "d", "e", "f", "g"] {
            back_up(&files, "m-server.toml", text);
        }
        let files = files.0.into_inner();
        let names: Vec<_> = (1..=5).map(|i| format!("m-server-{i}.toml.bak")).collect();
        assert_eq!(files.keys().cloned().collect::<Vec<_>>(), names);
        assert_eq!(files.into_values().collect::<String>(), "gfedc");
    }
}
