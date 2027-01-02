//! What the box over a scholarship button says, `ScholarshipTooltip`.
use crate::json::{self, Object, Result, Value, names, object, or};

names! {
    /// `ScholarshipTooltipLines.TextCondition`.
    When { Always = "always", Met = "met", Unmet = "unmet" }
}

/// One kind of line. A key replaces the text that the mod has for it.
#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    Title,
    Group(Option<String>),
    Description,
    Stage(Option<String>),
    Status { not_met: Option<String>, met: Option<String> },
    Hint(Option<String>),
    ActionPerform { key: Option<String>, open: Option<String> },
    ActionEffects,
    Costs(Option<String>),
    GrantHint(Option<String>),
    Text { key: String, when: When },
}

impl Line {
    fn read(json: &Object) -> Result<Line> {
        let kind = json::id(json, "type")?;
        let maybe = |name: &str| json::maybe::<String>(json, name);
        Ok(match kind.strip_prefix("modonomicon:").unwrap_or(&kind) {
            "title" => Line::Title,
            "group" => Line::Group(maybe("key")?),
            "description" => Line::Description,
            "stage" => Line::Stage(maybe("key")?),
            "status" => Line::Status { not_met: maybe("not_met_key")?, met: maybe("met_key")? },
            "hint" => Line::Hint(maybe("key")?),
            "action_perform" => Line::ActionPerform { key: maybe("key")?, open: maybe("open_key")? },
            "action_effects" => Line::ActionEffects,
            "costs" => Line::Costs(maybe("header_key")?),
            "grant_hint" => Line::GrantHint(maybe("key")?),
            "text" => Line::Text { key: json::need(json, "key")?, when: or(json, "condition", When::Always)? },
            _ => return Err(format!("Unknown scholarship tooltip line type {kind}")),
        })
    }
}

pub fn standard() -> Vec<Line> {
    vec![Line::Title, Line::ActionEffects, Line::Costs(None), Line::GrantHint(None)]
}

pub fn read(value: &Value) -> Result<Vec<Line>> {
    let Value::Array(lines) = value else { return Err(format!("Not a list: {value}")) };
    lines.iter().map(|line| Line::read(object(line))).collect()
}
