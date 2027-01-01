//! `theme.toml`: how a theme is called, what it is made of, and what an owner may change in it without touching files.

use crate::ThemeError;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::fmt::Write;

type Labels = BTreeMap<String, String>;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    /// The theme that this one changes. All of them end with the standard one.
    pub parent: Option<String>,
    /// Files of `assets` that go to every page. Those of the parent go first.
    #[serde(default)]
    pub styles: Vec<String>,
    #[serde(default)]
    pub scripts: Vec<String>,
    /// As they are written: a child may name only what it changes in a setting of its parent.
    #[serde(default)]
    pub settings: Vec<toml::Table>,
}
/// One field of the form.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Setting {
    /// In templates `settings.ink`, in styles `var(--ink)`.
    pub name: String,
    pub label: Labels,
    #[serde(default, skip_serializing_if = "Labels::is_empty")]
    pub hint: Labels,
    #[serde(flatten)]
    pub kind: Kind,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Kind {
    Color {
        default: String,
        /// Letters of this colour lie on those ones, so they have to differ enough to be read.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        on: Vec<String>,
    },
    Choice {
        default: String,
        choices: Vec<Choice>,
    },
    Number {
        default: f64,
        min: f64,
        max: f64,
        /// `rem`, `px`, …
        #[serde(default)]
        unit: String,
    },
    Switch {
        default: bool,
    },
    Text {
        #[serde(default)]
        default: String,
    },
    /// An uploaded file. Nothing is chosen at first.
    Picture,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    pub value: String,
    pub label: Labels,
    /// What it means in styles, if they need it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub css: Option<String>,
}

const LONGEST: usize = 500;

fn color(v: &str) -> bool {
    v.len() == 7 && v.starts_with('#') && v[1..].bytes().all(|b| b.is_ascii_hexdigit())
}
/// What goes into styles must not close the rule that it stands in, and must not load anything.
fn harmless(css: &str) -> bool {
    css.len() <= LONGEST && !css.contains(['{', '}', ';', '<', '\\', '@']) && !css.contains("/*") && !css.to_lowercase().contains("url(")
}
impl Setting {
    pub fn default(&self) -> Value {
        match &self.kind {
            Kind::Color { default, .. } | Kind::Choice { default, .. } | Kind::Text { default } => default.clone().into(),
            Kind::Number { default, .. } => (*default).into(),
            Kind::Switch { default } => (*default).into(),
            Kind::Picture => Value::Null,
        }
    }
    /// Whether an owner may set it so.
    pub fn fits(&self, v: &Value) -> bool {
        match &self.kind {
            Kind::Color { .. } => v.as_str().is_some_and(color),
            Kind::Choice { choices, .. } => v.as_str().is_some_and(|v| choices.iter().any(|c| c.value == v)),
            Kind::Number { min, max, .. } => v.as_f64().is_some_and(|n| (*min..=*max).contains(&n)),
            Kind::Switch { .. } => v.is_boolean(),
            Kind::Text { .. } => v.as_str().is_some_and(|t| t.chars().count() <= LONGEST),
            Kind::Picture => {
                v.is_null() || v.as_str().is_some_and(|id| id.len() == 36 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-'))
            }
        }
    }
    /// What `var(--name)` is.
    fn css(&self, v: &Value) -> Option<String> {
        match &self.kind {
            Kind::Color { .. } => v.as_str().map(str::to_string),
            Kind::Choice { choices, .. } => choices.iter().find(|c| Some(c.value.as_str()) == v.as_str())?.css.clone(),
            Kind::Number { unit, .. } => Some(format!("{}{unit}", v.as_f64()?)),
            Kind::Switch { .. } | Kind::Text { .. } | Kind::Picture => None,
        }
    }
    fn check(&self) -> Result<(), String> {
        let name = self.name.as_bytes();
        if !name.first().is_some_and(u8::is_ascii_lowercase)
            || name.len() > 40
            || !name.iter().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_')
        {
            return Err("a name is lowercase letters, digits and _, for example accent_dark".into());
        }
        if self.label.is_empty() {
            return Err("it has no label".into());
        }
        let bad = match &self.kind {
            Kind::Number { min, max, unit, .. } => min > max || !unit.bytes().all(|b| b.is_ascii_alphabetic() || b == b'%'),
            Kind::Choice { choices, .. } => choices.iter().any(|c| c.css.as_deref().is_some_and(|css| !harmless(css))),
            _ => false,
        };
        if bad || (self.kind != Kind::Picture && !self.fits(&self.default())) {
            return Err(format!("the default value does not fit: it has to be {}", self.wanted()));
        }
        Ok(())
    }
    /// In words, for whoever writes a theme.
    fn wanted(&self) -> String {
        match &self.kind {
            Kind::Color { .. } => "a colour of six digits, for example #0a7ea4".into(),
            Kind::Choice { choices, .. } => {
                let all: Vec<&str> = choices.iter().map(|c| c.value.as_str()).collect();
                format!("one of {}, and their css cannot have braces, semicolons or url()", all.join(", "))
            }
            Kind::Number { min, max, unit, .. } => {
                format!("a number from {min} to {max}, in {}", if unit.is_empty() { "no unit" } else { unit })
            }
            Kind::Switch { .. } => "true or false".into(),
            Kind::Text { .. } => format!("a text of up to {LONGEST} characters"),
            Kind::Picture => "empty".into(),
        }
    }
}

impl Manifest {
    pub fn parse(code: &str, text: &[u8]) -> Result<Self, ThemeError> {
        let bad = |e: String| ThemeError::Manifest(format!("{code}/theme.toml: {e}"));
        toml::from_str(&String::from_utf8_lossy(text)).map_err(|e| bad(e.to_string()))
    }
}

/// Everything that can be set in a theme and in those that it is made of, still as it is written. What a child says
/// about a setting of its parent covers only what it says, and the setting stays at its place in the form.
pub fn merge(all: &mut Vec<toml::Table>, child: Vec<toml::Table>) {
    for s in child {
        let same = |x: &&mut toml::Table| x.get("name").is_some() && x.get("name") == s.get("name");
        match all.iter_mut().find(same) {
            // Of another kind it is another setting, and nothing of the old one fits it.
            Some(old) if s.get("kind").is_none_or(|k| old.get("kind") == Some(k)) => old.extend(s),
            Some(old) => *old = s,
            None => all.push(s),
        }
    }
}
/// `code` is the last theme that has said anything about them.
pub fn read(code: &str, all: &[toml::Table]) -> Result<Vec<Setting>, ThemeError> {
    let one = |t: &toml::Table| {
        let name = t.get("name").and_then(|n| n.as_str()).unwrap_or("without a name");
        let bad = |e: String| ThemeError::Manifest(format!("{code}/theme.toml: setting \"{name}\": {e}"));
        let s: Setting = t.clone().try_into().map_err(|e: toml::de::Error| bad(e.message().into()))?;
        s.check().map_err(bad)?;
        Ok(s)
    };
    all.iter().map(one).collect()
}
/// What is in force. A value that does not fit any more, say after an update of the theme, gives way to the default.
pub fn effective(all: &[Setting], own: &Map<String, Value>) -> Map<String, Value> {
    let value = |s: &Setting| own.get(&s.name).filter(|v| s.fits(v)).cloned().unwrap_or_else(|| s.default());
    all.iter().map(|s| (s.name.clone(), value(s))).collect()
}
/// The rule that goes after all styles of the theme.
pub fn css(all: &[Setting], values: &Map<String, Value>) -> String {
    let mut out = String::from(":root {\n");
    for s in all {
        if let Some(v) = values.get(&s.name).and_then(|v| s.css(v)) {
            let _ = writeln!(out, "  --{}: {v};", s.name.replace('_', "-"));
        }
    }
    out + "}\n"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const THEME: &str = r##"
        name = "X"
        version = "1.0.0"
        styles = ["x.css"]
        [[settings]]
        name = "ink"
        label = { en = "Text" }
        kind = "color"
        default = "#101010"
        on = ["paper"]
        [[settings]]
        name = "letters"
        label = { en = "Font" }
        kind = "choice"
        default = "plain"
        choices = [{ value = "plain", label = { en = "Plain" }, css = "sans-serif" }, { value = "book", label = { en = "Book" }, css = "Georgia, serif" }]
        [[settings]]
        name = "corner_size"
        label = { en = "Corners" }
        kind = "number"
        default = 0
        min = 0
        max = 2
        unit = "rem"
        [[settings]]
        name = "logo"
        label = { en = "Logo" }
        kind = "picture"
    "##;

    fn settings(text: &str) -> Result<Vec<Setting>, ThemeError> {
        read("x", &Manifest::parse("x", text.as_bytes())?.settings)
    }

    #[test]
    fn values_become_styles_only_if_they_fit() {
        let all = settings(THEME).unwrap();
        let own = json!({ "ink": "red;} body{display:none", "letters": "book", "corner_size": 0.5, "logo": "../x", "gone": 1 });
        let v = effective(&all, own.as_object().unwrap());
        assert_eq!(Value::Object(v.clone()), json!({ "ink": "#101010", "letters": "book", "corner_size": 0.5, "logo": null }));
        assert_eq!(css(&all, &v), ":root {\n  --ink: #101010;\n  --letters: Georgia, serif;\n  --corner-size: 0.5rem;\n}\n");
        let fits = |name: &str, v: Value| all.iter().find(|s| s.name == name).unwrap().fits(&v);
        assert!(
            fits("ink", json!("#FFaa00")) && !fits("ink", json!("#fff")) && !fits("corner_size", json!(3)) && !fits("letters", json!("x"))
        );
    }

    #[test]
    fn a_strange_theme_is_refused_with_a_reason() {
        let with = |from: &str, to: &str| settings(&THEME.replace(from, to)).unwrap_err().to_string();
        assert!(with("name = \"ink\"", "name = \"Ink!\"").contains("a name is lowercase"));
        assert!(with("#101010", "black").contains("setting \"ink\""));
        assert!(with("default = 0", "default = 14").contains("a number from 0 to 2, in rem"));
        assert!(with("default = \"plain\"", "default = \"bold\"").contains("one of plain, book"));
        assert!(with("Georgia, serif", "x; } @import 'evil'").contains("setting \"letters\""));
        assert!(with("Georgia, serif", "url(//evil)").contains("setting \"letters\""));
        assert!(with("kind = \"picture\"", "").contains("setting \"logo\": missing field `kind`"));
        assert!(with("styles", "stiles").contains("theme.toml"));
    }

    #[test]
    fn a_child_changes_only_what_it_names() {
        let mut all = Manifest::parse("x", THEME.as_bytes()).unwrap().settings;
        let child = r##"
            name = "Y"
            version = "1"
            [[settings]]
            name = "ink"
            default = "#202020"
            [[settings]]
            name = "logo"
            kind = "text"
            label = { en = "Words instead of a logo" }
            [[settings]]
            name = "banner"
            kind = "picture"
            label = { en = "Banner" }
        "##;
        merge(&mut all, Manifest::parse("y", child.as_bytes()).unwrap().settings);
        let all = read("y", &all).unwrap();
        assert_eq!(all.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["ink", "letters", "corner_size", "logo", "banner"]);
        assert_eq!((all[0].default(), &all[0].label["en"]), (json!("#202020"), &"Text".to_string()));
        assert!(matches!(&all[0].kind, Kind::Color { on, .. } if on == &["paper"]), "the rest is as it was");
        assert_eq!(all[3].kind, Kind::Text { default: String::new() }, "another kind is another setting");
    }
}
