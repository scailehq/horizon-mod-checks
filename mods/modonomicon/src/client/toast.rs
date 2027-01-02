//! The messages in the corner about research: `ResearchToastMessage` and `ResearchToast`.
use super::canvas::{Canvas, WHITE};
use super::room::word;
use crate::engine;
use crate::model::Icon;
use crate::network::{Heard, What};
use crate::research::data::{Data, Stage};
use crate::wrap;
use mod_api::{ClientHost, ModToast, Text};

const WIDE: i32 = 160;
const HIGH: i32 = 32;

fn stage<'a>(data: &'a Data, id: &str) -> Option<&'a Stage> {
    let (node, at) = data.stages.get(id)?;
    data.node(node)?.stages.get(*at)
}

pub struct Toast {
    description: Text,
    title: Vec<Text>,
    icon: Option<Icon>,
}

impl Toast {
    fn new(host: &dyn ClientHost, data: &Data, heard: &Heard) -> Option<(Text, Toast)> {
        let id = &heard.id;
        let (toast, description) = match heard.what {
            What::Fact => (&data.facts.get(id)?.toast, "fact"),
            What::Value => (&data.values.get(id)?.toast, "value"),
            What::Node => (&data.node(id)?.toast, "node"),
            What::Stage => (&stage(data, id)?.toast, "stage"),
        };
        let toast = toast.as_ref()?;
        let mut arguments = toast.arguments.clone();
        if heard.what == What::Value {
            arguments.push(Text::literal(heard.now.to_string()));
        }
        let title = Text::translate(toast.title.clone(), arguments);
        let description = match &toast.description {
            Some(key) => word(key),
            None => word(&format!("research_toast.modonomicon.research.{description}")),
        };
        let lines = wrap::split(host, &title, 125);
        Some((title, Toast { description, title: lines, icon: toast.icon.clone() }))
    }

    /// The game slides it in and out, and keeps it as long as one of its own.
    pub fn draw(&self, canvas: &mut Canvas<'_>) {
        canvas.sprite_named("minecraft:toast/advancement", [0, 0, WIDE, HIGH], WHITE);
        if let [line] = &self.title[..] {
            canvas.text(&self.description, 30, 7, 0xFFFF_FF00, false);
            canvas.text(line, 30, 18, WHITE, false);
        } else {
            let top = HIGH / 2 - self.title.len() as i32 * 9 / 2;
            for (number, line) in self.title.iter().enumerate() {
                canvas.text(line, 30, top + 9 * number as i32, WHITE, false);
            }
        }
        if let Some(icon) = &self.icon {
            canvas.icon(icon, 8, 8);
        }
        canvas.flush();
    }
}

/// `showNoResultToast`.
pub fn nothing_found(host: &dyn ClientHost) {
    let toast = ModToast::new(word(crate::i18n::RECIPE_LOOKUP_NO_RESULT)).display_time(2000).token("no_result");
    if let Err(why) = host.add_toast(toast) {
        crate::log::warn(&format!("The game didn't take a message: {why:?}"));
    }
}

pub fn heard(host: &dyn ClientHost, data: &Data, all: &[Heard]) {
    for (title, toast) in all.iter().filter_map(|heard| Toast::new(host, data, heard)) {
        engine::toast(title, toast);
    }
}
