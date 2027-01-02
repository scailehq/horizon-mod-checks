//! Settings files as MezzConfig keeps them for JEI: `config/jei/client/<name>`, with the pack's own
//! defaults beside it in `default/`, and older JEI files taken over once.
use super::value::Raw;
use mod_api::{ClientHost, ConfigPath};

/// What is at a name.
pub enum Look {
    /// Nothing.
    Missing,
    /// Text.
    Text(String),
    /// Something that isn't text.
    NoText,
    /// Something that can't be read now, and why.
    Unreadable(String),
}

/// Where the files are.
pub trait Folder {
    /// A file as it is. None where nothing is.
    fn bytes(&self, name: &str) -> Result<Option<Vec<u8>>, String>;
    /// Writes a file as it is.
    fn write_bytes(&self, name: &str, bytes: &[u8]) -> bool;
    /// A file's text.
    fn read(&self, name: &str) -> Option<String> {
        String::from_utf8(self.bytes(name).ok()??).ok()
    }
    /// Writes a text.
    fn write(&self, name: &str, text: &str) -> bool {
        self.write_bytes(name, text.as_bytes())
    }
}

/// Reads a file, and says why when that goes wrong.
pub fn look(folder: &dyn Folder, name: &str) -> Look {
    match folder.bytes(name) {
        Ok(None) => Look::Missing,
        Ok(Some(bytes)) => String::from_utf8(bytes).map_or(Look::NoText, Look::Text),
        Err(why) => Look::Unreadable(why),
    }
}

/// The game's config folder.
pub struct Shared<'a>(pub &'a dyn ClientHost);

impl Folder for Shared<'_> {
    fn bytes(&self, name: &str) -> Result<Option<Vec<u8>>, String> {
        let path = ConfigPath::new(name).map_err(|error| error.to_string())?;
        if self.0.config_files().stat(&path).map_err(|error| error.to_string())?.is_none() {
            return Ok(None);
        }
        self.0.config_files().read(&path).map(Some).map_err(|error| error.to_string())
    }
    fn write_bytes(&self, name: &str, bytes: &[u8]) -> bool {
        match ConfigPath::new(name).and_then(|path| self.0.config_files().write(&path, bytes)) {
            Ok(()) => true,
            Err(error) => {
                crate::log::error(format_args!("Failed to save config file {name}: {error}"));
                false
            }
        }
    }
}

/// Keeps a copy beside a file, as `name.bak.1`. The older ones move up, and there are at most five.
pub fn back_up(folder: &dyn Folder, name: &str) {
    let copy = |number: u32| format!("{name}.bak.{number}");
    let read = |name: &str| folder.bytes(name).ok().flatten();
    let Some(bytes) = read(name) else { return };
    if read(&copy(1)).as_ref() == Some(&bytes) {
        return;
    }
    for number in (1..5).rev() {
        if let Some(older) = read(&copy(number)) {
            folder.write_bytes(&copy(number + 1), &older);
        }
    }
    folder.write_bytes(&copy(1), &bytes);
}

/// What a setting is, for reading, writing and showing it.
pub struct Entry<C> {
    /// Its part of the file.
    pub category: &'static str,
    /// Its name there.
    pub name: &'static str,
    /// Which values it can have, in words.
    pub valid: fn() -> String,
    /// What it is now.
    pub get: fn(&C) -> Raw,
    /// Changes it, and says what is wrong with the value. False when it couldn't be used.
    pub set: fn(&mut C, &Raw) -> (bool, Vec<String>),
    /// Where older files have it: the part, the name, and how it became what it is now.
    pub old: &'static [(&'static str, &'static str, Option<fn(&Raw) -> Option<Raw>>)],
}

/// One settings file.
pub struct Sheet<C: 'static> {
    /// Its name.
    pub name: &'static str,
    /// The start of its words in the language files.
    pub words: &'static str,
    /// Whether it belongs to this installation of the game: those files name their words only by key.
    pub installed: bool,
    /// Its settings, in order.
    pub entries: fn() -> &'static [Entry<C>],
    /// How an older file wrote its one setting, when that is another way.
    pub older: Option<fn(&str) -> Option<Raw>>,
}

/// One `[part]` of a file with its `name = value` lines, or something wrong.
enum Line<'a> {
    Value(&'a str, &'a str, Result<Raw, String>),
    Wrong(String),
}

fn word(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn lines(text: &str) -> Vec<(usize, Line<'_>)> {
    let mut out = Vec::new();
    let mut category = "";
    for (i, line) in text.lines().enumerate() {
        let number = i + 1;
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|rest| rest.trim_end().strip_suffix(']')).filter(|name| word(name)) {
            category = name;
        } else if line.trim_start().starts_with('[') {
            category = "";
            out.push((number, Line::Wrong("Encountered an invalid category declaration".into())));
        } else if category.is_empty() {
            out.push((number, Line::Wrong("Expected a '[category]' here.".into())));
        } else {
            match line.split_once('=').map(|(name, value)| (name.trim(), value.trim())).filter(|(name, _)| word(name)) {
                Some((name, value)) => out.push((number, Line::Value(category, name, Raw::read(value)))),
                None => out.push((number, Line::Wrong("Encountered an invalid line.".into()))),
            }
        }
    }
    out
}

impl<C: Clone + Default> Sheet<C> {
    fn path(&self) -> String {
        format!("jei/client/{}", self.name)
    }

    fn entry(&self, category: &str, name: &str) -> Option<&'static Entry<C>> {
        (self.entries)().iter().find(|entry| entry.category == category && entry.name == name)
    }

    /// Reads a file over `values`. Returns how many things were wrong with it.
    fn apply(&self, name: &str, text: &str, values: &mut C) -> usize {
        let mut wrong = 0;
        let mut told = |number: usize, why: &str| {
            wrong += 1;
            if wrong <= 100 {
                crate::log::error(format_args!("{why}\nConfig file: {name}\nLine #{number}"));
            }
        };
        let mut seen = Vec::new();
        for (number, line) in lines(text) {
            match line {
                Line::Wrong(why) => told(number, &why),
                Line::Value(_, _, Err(why)) => told(number, &format!("Invalid encoded config value: {why}")),
                Line::Value(category, name, Ok(raw)) => match self.entry(category, name) {
                    None => told(number, &format!("'{category}.{name}' is not a valid config key.")),
                    Some(entry) => {
                        if seen.contains(&(category, name)) {
                            told(number, &format!("Config value '{category}.{name}' was declared more than once; the last usable value wins."));
                        }
                        seen.push((category, name));
                        for why in (entry.set)(values, &raw).1 {
                            told(number, &why);
                        }
                    }
                },
            }
        }
        wrong
    }

    /// Reads an older JEI's file: what moved since goes to its new place, unless the file has that too.
    fn take_over(&self, text: &str, values: &mut C) -> bool {
        if let (Some(older), [entry]) = (self.older, (self.entries)()) {
            let mut category = "";
            let mut found = None;
            for line in text.lines() {
                if let Some(name) = line.trim().strip_prefix('[').and_then(|rest| rest.strip_suffix(']')).filter(|name| word(name)) {
                    category = name;
                } else if let Some((name, value)) = line.split_once('=')
                    && category == entry.category
                    && name.trim() == entry.name
                {
                    found = Some(value);
                }
            }
            return found.and_then(older).is_some_and(|raw| (entry.set)(values, &raw).0);
        }
        let read: Vec<_> = lines(text)
            .into_iter()
            .filter_map(|(_, line)| match line {
                Line::Value(category, name, Ok(raw)) => Some((category, name, raw)),
                _ => None,
            })
            .collect();
        let mut any = false;
        for (category, name, raw) in &read {
            if let Some(entry) = self.entry(category, name) {
                any |= (entry.set)(values, raw).0;
                continue;
            }
            for entry in (self.entries)() {
                if read.iter().any(|(category, name, _)| *category == entry.category && *name == entry.name) {
                    continue;
                }
                for (_, _, change) in entry.old.iter().filter(|(old, old_name, _)| old == category && old_name == name) {
                    let raw = change.map_or(Some(raw.clone()), |change| change(raw));
                    any |= raw.is_some_and(|raw| (entry.set)(values, &raw).0);
                }
            }
        }
        any
    }

    /// `load`: the values that are built in, then the pack's, then the player's. `player` is the id
    /// older files are under.
    pub fn load(&self, folder: &dyn Folder, player: Option<&str>, words: &dyn Fn(&str) -> Option<String>) -> C {
        let own = self.path();
        let mut values = self.load_from(folder, &format!("jei/client/default/{}", self.name), &own, words);
        if !matches!(look(folder, &own), Look::Missing) {
            return values;
        }
        let older = player.map(|id| format!("jei/players/{id}/{}", self.name)).into_iter().chain([format!("jei/{}", self.name)]);
        for older in older {
            let Some(text) = folder.read(&older) else { continue };
            back_up(folder, &older);
            let mut taken = values.clone();
            if self.take_over(&text, &mut taken) && folder.write(&own, &self.write(&taken, words)) {
                crate::log::info(format_args!("Migrated legacy config file '{older}' to '{own}'; the source was preserved."));
                values = taken;
            }
            break;
        }
        values
    }

    /// Reads the pack's file, and over it the other one.
    pub fn load_from(&self, folder: &dyn Folder, pack: &str, own: &str, words: &dyn Fn(&str) -> Option<String>) -> C {
        let mut values = C::default();
        match look(folder, pack) {
            Look::Text(text) => self.read_right(folder, pack, &text, &mut values, words),
            Look::NoText => self.read_right(folder, pack, "not text", &mut values, words),
            Look::Unreadable(why) => crate::log::error(format_args!("Failed to load config file '{pack}': {why}")),
            Look::Missing => {
                folder.write(pack, &self.write(&values, words));
            }
        }
        match look(folder, own) {
            Look::Text(text) => {
                self.read_right(folder, own, &text, &mut values, words);
                return values;
            }
            Look::NoText => {
                self.read_right(folder, own, "not text", &mut values, words);
                return values;
            }
            Look::Unreadable(why) => {
                crate::log::error(format_args!("Failed to load config file '{own}': {why}"));
                return values;
            }
            Look::Missing => {}
        }
        values
    }

    fn read_right(&self, folder: &dyn Folder, name: &str, text: &str, values: &mut C, words: &dyn Fn(&str) -> Option<String>) {
        let wrong = self.apply(name, text, values);
        if wrong > 0 {
            back_up(folder, name);
            crate::log::warn(format_args!("Correcting malformed config file '{name}' after {wrong} problem(s); the original is preserved at '{name}.bak.1'."));
            folder.write(name, &self.write(values, words));
        }
    }

    /// Writes the player's file.
    pub fn save(&self, folder: &dyn Folder, values: &C, words: &dyn Fn(&str) -> Option<String>) {
        folder.write(&self.path(), &self.write(values, words));
    }

    /// The text of a file with these values, with what each setting does.
    pub fn write(&self, values: &C, words: &dyn Fn(&str) -> Option<String>) -> String {
        let default = C::default();
        let mut out = String::new();
        let note = |out: &mut String, indent: &str, start: &str, text: &str| {
            for line in format!("{start}{text}").split('\n') {
                out.push_str(&format!("{indent}# {line}\n"));
            }
        };
        if self.installed {
            out.push_str("# Config for this game installation.\n\n");
        }
        let said = |key: &str| words(key).filter(|_| !self.installed).unwrap_or_else(|| key.to_owned());
        let mut category = "";
        for entry in (self.entries)() {
            if entry.category != category {
                if !category.is_empty() {
                    out.push('\n');
                }
                category = entry.category;
                let key = format!("{}.{category}", self.words);
                note(&mut out, "", "Name: ", &said(&key));
                note(&mut out, "", "Description: ", &said(&format!("{key}.description")));
                out.push_str(&format!("[{category}]\n"));
            }
            let key = format!("{}.{category}.{}", self.words, entry.name);
            note(&mut out, "\t", "Name: ", &said(&key));
            note(&mut out, "\t", "Description: ", &said(&format!("{key}.description")));
            note(&mut out, "\t", "Valid Values: ", &(entry.valid)());
            note(&mut out, "\t", "Default Value: ", &(entry.get)(&default).write());
            out.push_str(&format!("\t{} = {}\n\n", entry.name, (entry.get)(values).write()));
        }
        out.push('\n');
        out
    }
}

/// Makes the values of a settings file and the list of its settings from one table.
macro_rules! sheet {
    (
        $(#[$doc:meta])* $config:ident, $entries:ident;
        $($(#[$part_doc:meta])* $part:ident: $Part:ident = $category:literal {
            $($(#[$field_doc:meta])* $field:ident: $type:ty = $default:expr, $name:literal $(, $range:expr)? $(=> $($old:literal . $old_name:literal $(as $change:expr)?),+)?;)*
        })*
    ) => {
        $(#[$doc])*
        #[derive(Clone, Debug, Default, PartialEq)]
        pub struct $config { $($(#[$part_doc])* pub $part: $Part,)* }
        $(
            $(#[$part_doc])*
            #[derive(Clone, Debug, PartialEq)]
            pub struct $Part { $($(#[$field_doc])* pub $field: $type,)* }
            impl Default for $Part {
                fn default() -> Self { Self { $($field: $default,)* } }
            }
        )*
        /// Every setting, in the file's order.
        pub fn $entries() -> &'static [$crate::config::file::Entry<$config>] {
            const ALL: &[$crate::config::file::Entry<$config>] = &[$($($crate::config::file::Entry {
                category: $category,
                name: $name,
                valid: || <$type as Kind>::valid(sheet!(@range $($range)?)),
                get: |config| config.$part.$field.write(),
                set: |config, raw| {
                    let read = <$type as Kind>::read(raw, sheet!(@range $($range)?));
                    let usable = read.value.is_some();
                    if let Some(value) = read.value { config.$part.$field = value; }
                    (usable, read.wrong)
                },
                old: &[$($(($old, $old_name, sheet!(@change $($change)?)),)+)?],
            },)*)*];
            ALL
        }
    };
    (@range) => { (i32::MIN, i32::MAX) };
    (@range $range:expr) => { $range };
    (@change) => { None };
    (@change $change:expr) => { Some($change) };
}
pub(crate) use sheet;

#[cfg(test)]
pub mod pretend {
    //! A folder that is only in memory.
    use super::Folder;
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    #[derive(Default)]
    pub struct Files(RefCell<BTreeMap<String, Vec<u8>>>);

    impl Files {
        pub fn with(files: &[(&str, &str)]) -> Self {
            let all = Self::default();
            for (name, text) in files {
                all.write(name, text);
            }
            all
        }
        pub fn text(&self, name: &str) -> String {
            self.read(name).unwrap_or_else(|| panic!("no file {name}"))
        }
        pub fn has(&self, name: &str) -> bool {
            self.0.borrow().contains_key(name)
        }
        pub fn count_backups(&self) -> usize {
            self.0.borrow().keys().filter(|name| name.contains(".bak.")).count()
        }
    }
    impl Folder for Files {
        fn bytes(&self, name: &str) -> Result<Option<Vec<u8>>, String> {
            Ok(self.0.borrow().get(name).cloned())
        }
        fn write_bytes(&self, name: &str, bytes: &[u8]) -> bool {
            self.0.borrow_mut().insert(name.into(), bytes.into());
            true
        }
    }
}
