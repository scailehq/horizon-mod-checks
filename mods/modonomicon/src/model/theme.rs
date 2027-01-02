//! How a book looks, `BookThemeData` and what is in it.
use crate::ids::own;
use crate::json::{self, Object, Result, Value, names, object, or};

/// A picture of the interface, `GuiSprite`. A size below zero is asked of the picture itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Sprite {
    pub id: String,
    pub width: i32,
    pub height: i32,
    pub tint: u32,
}

impl Sprite {
    pub fn new(id: impl Into<String>, width: i32, height: i32) -> Sprite {
        Sprite { id: id.into(), width, height, tint: u32::MAX }
    }

    pub fn empty() -> Sprite {
        Sprite::new("minecraft:missingno", 0, 0)
    }

    pub fn read(value: &Value) -> Result<Sprite> {
        if let Value::Object(json) = value {
            return Ok(Sprite::new(json::id(json, "sprite")?, or(json, "width", -1)?, or(json, "height", -1)?));
        }
        <json::Id as json::Read>::read("sprite", value).map(|id| Sprite::new(id.0, -1, -1))
    }

    pub fn maybe(json: &Object, name: &str) -> Result<Sprite> {
        json.get(name).map_or_else(|| Ok(Sprite::empty()), Sprite::read)
    }

    /// Whether it is `GuiSprite.EMPTY`. One that has to be asked for its size isn't.
    pub fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0
    }
}

/// `GuiButtonSprites`.
#[derive(Clone, Debug, PartialEq)]
pub struct Buttons {
    pub normal: Sprite,
    pub hover: Sprite,
    pub pressed: Option<Sprite>,
}

impl Buttons {
    pub fn new(normal: Sprite, hover: Sprite) -> Buttons {
        Buttons { normal, hover, pressed: None }
    }

    pub fn state(&self, hovered: bool, pressed: bool) -> &Sprite {
        match &self.pressed {
            Some(down) if pressed => down,
            _ if hovered && !self.hover.is_empty() => &self.hover,
            _ => &self.normal,
        }
    }

    /// `categoryButtonSpritesFromJson`.
    pub fn read(json: &Object) -> Result<Buttons> {
        if !["normal", "hover", "pressed"].iter().any(|name| json.contains_key(*name)) {
            let normal = Sprite::read(&Value::Object(json.clone()))?;
            return Ok(Buttons::new(normal.clone(), normal));
        }
        let normal = Sprite::read(json.get("normal").ok_or("Missing normal")?)?;
        let hover = json.get("hover").map(Sprite::read).transpose()?.unwrap_or_else(|| normal.clone());
        Ok(Buttons { normal, hover, pressed: json.get("pressed").map(Sprite::read).transpose()? })
    }
}

/// `BookThemeLayout`: how far the parts of a book are moved.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    /// From the left, from the top, wider and higher.
    pub book_text: [i32; 4],
    pub index_text: [i32; 4],
    pub category_button: [i32; 2],
    pub search_button: [i32; 2],
    pub read_all_button_y: i32,
    pub category_icon_scale: f32,
    pub side_button_overlap: i32,
    pub category_icon: [i32; 2],
}

/// `BookDirectConnectionTheme`: lines between the entries that are drawn instead of put together from pictures.
#[derive(Clone, Debug, PartialEq)]
pub struct Lines {
    pub width: f32,
    pub opacity: f32,
    pub brightness: f32,
    pub oscillation: bool,
    pub amplitude: f32,
    pub speed: f32,
    pub connected: u32,
    pub available: u32,
    pub discovered: u32,
}

names! {
    /// `NodeConnectionRendererType`.
    Connections { Sprite = "sprite", Direct = "direct" }
}

/// `BookNodeSettings`.
#[derive(Clone, Debug, PartialEq)]
pub struct Nodes {
    pub connections: Connections,
    pub lines: Lines,
    pub name_background: Sprite,
    pub name_tint: u32,
    pub name_color: u32,
}

/// `BookThemeData`.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub id: String,
    pub kind: String,
    pub layout: Layout,
    pub category_button: Sprite,
    pub marker: Sprite,
    pub title_color: u32,
    pub text_color: u32,
    pub tab_dim_color: u32,
    pub nodes: Nodes,
}

fn color(json: &Object, name: &str, other: u32) -> Result<u32> {
    Ok(or(json, name, other as i32)? as u32)
}

impl Theme {
    pub fn read(json: &Object) -> Result<Theme> {
        let standard = own("default");
        let part = |name: &str| match json.get(name) {
            Some(_) => json::need_object(json, name),
            None => Ok(object(&Value::Null)),
        };
        let (layout, content) = (part("layout")?, part("content")?);
        let (palette, node) = (part("palette")?, part("node")?);
        let inner = |name: &str| match node.get(name) {
            Some(_) => json::need_object(node, name),
            None => Ok(object(&Value::Null)),
        };
        let (lines, names) = (inner("direct_connections")?, inner("entry_name_style")?);
        let four = |name: &str| -> Result<[i32; 4]> {
            let one = |side: &str| or(layout, &format!("{name}_offset_{side}"), 0);
            Ok([one("x")?, one("y")?, one("width")?, one("height")?])
        };
        let connections: String = or(node, "connection_renderer", "sprite".to_owned())?;
        Ok(Theme {
            id: json::id_or(json, "id", &standard)?,
            kind: json::id_or(json, "type", &standard)?,
            layout: Layout {
                book_text: four("book_text")?,
                index_text: four("index_text")?,
                category_button: [or(layout, "category_button_x_offset", 0)?, or(layout, "category_button_y_offset", 2)?],
                search_button: [or(layout, "search_button_x_offset", 0)?, or(layout, "search_button_y_offset", 0)?],
                read_all_button_y: or(layout, "read_all_button_y_offset", 0)?,
                category_icon_scale: or(layout, "category_button_icon_scale", 1.0)?,
                side_button_overlap: or(layout, "side_button_frame_overlap", 0)?,
                category_icon: [
                    or(layout, "category_button_icon_x_offset", 0)?,
                    or(layout, "category_button_icon_y_offset", 0)?,
                ],
            },
            category_button: Sprite::maybe(content, "default_category_button_sprite")?,
            marker: Sprite::maybe(content, "marker_indicator")?,
            title_color: color(palette, "default_title_color", 0xFF00_0000)?,
            text_color: color(palette, "default_text_color", 0xFF00_0000)?,
            tab_dim_color: color(palette, "tab_overlay_dim_color", 0x6000_0000)?,
            nodes: Nodes {
                connections: Connections::by_name(&connections).unwrap_or(Connections::Sprite),
                lines: Lines {
                    width: or(lines, "width", 2.25)?,
                    opacity: or(lines, "opacity", 1.0)?,
                    brightness: or(lines, "brightness", 1.75)?,
                    oscillation: or(lines, "oscillation", true)?,
                    amplitude: or(lines, "oscillation_amplitude", 5.0)?,
                    speed: or(lines, "oscillation_speed", 1.0)?,
                    connected: color(lines, "connected_color", 0xBFFF_FFFF)?,
                    available: color(lines, "available_color", 0xFF00_FF00)?,
                    discovered: color(lines, "discovered_color", 0xFF00_00FF)?,
                },
                name_background: names.get("background").map(Sprite::read).transpose()?.unwrap_or_else(|| {
                    Sprite::new(own("modonomicon/themes/default/node/entry_backgrounds/name_background"), 200, 26)
                }),
                name_tint: color(names, "background_tint", u32::MAX)?,
                name_color: color(names, "text_color", u32::MAX)?,
            },
        })
    }
}

impl Default for Theme {
    fn default() -> Theme {
        // Nothing can be wrong with settings that aren't there.
        Theme::read(&Object::new()).expect("a theme without settings")
    }
}
