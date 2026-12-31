//! Menus and blocks as they lie in the database. A newer version of the program may have written there something that
//! this one does not know, and then the owner has gone back. What cannot be read is left out, one block or one line,
//! and everything else goes on: a shop must not stop because of a banner.

use super::layout::{Block, Slots};
use super::menu::MenuLine;
use serde_json::{Map, Value, json};
use std::collections::{BTreeSet, HashSet};
use uuid::Uuid;

/// The second one is how many lines have been left out.
pub(crate) fn lines(stored: Value) -> (Vec<MenuLine>, usize) {
    let (mut out, mut unread) = (Vec::new(), 0);
    for mut v in into_list(stored) {
        let children = v.as_object_mut().and_then(|o| o.remove("children")).unwrap_or_default();
        match serde_json::from_value::<MenuLine>(v) {
            Ok(mut line) => {
                let inside = lines(children);
                line.children = inside.0;
                unread += inside.1;
                out.push(line);
            }
            Err(_) => unread += 1,
        }
    }
    (out, unread)
}
/// The second one is how many blocks have been left out.
pub(crate) fn slots(stored: Value) -> (Slots, usize) {
    let (mut out, mut unread) = (Slots::new(), 0);
    let Value::Object(all) = stored else { return (out, 1) };
    for (slot, blocks) in all {
        let blocks = into_list(blocks).into_iter().filter_map(|b| match serde_json::from_value::<Block>(b) {
            Ok(b) => Some(b),
            Err(_) => {
                unread += 1;
                None
            }
        });
        let blocks: Vec<Block> = blocks.collect();
        out.insert(slot, blocks);
    }
    (out, unread)
}
fn into_list(v: Value) -> Vec<Value> {
    if let Value::Array(all) = v { all } else { vec![] }
}

/// Of all blocks, those that this version cannot show as well: their pictures are needed when the newer one is back.
pub(crate) fn pictures(stored: &Value) -> BTreeSet<Uuid> {
    let mut out = BTreeSet::new();
    walk(stored, &mut |key, text| {
        if key.ends_with("media_id") {
            out.extend(text.parse::<Uuid>());
        }
    });
    out
}
/// Every text with the name of its field; texts in a list go by the name of the list.
fn walk(v: &Value, f: &mut impl FnMut(&str, &str)) {
    match v {
        Value::Object(all) => {
            for (key, inside) in all {
                match inside {
                    Value::String(text) => f(key, text),
                    Value::Array(all) if all.iter().any(Value::is_string) => all.iter().filter_map(Value::as_str).for_each(|t| f(key, t)),
                    deeper => walk(deeper, f),
                }
            }
        }
        Value::Array(all) => all.iter().for_each(|x| walk(x, f)),
        _ => {}
    }
}

/// Texts that have been saved before. A language may leave the stores and come back, so what was written in it stays
/// where it was, although nobody can write anything new in it.
#[derive(Default)]
pub(crate) struct Before(HashSet<(String, String)>);
impl Before {
    pub fn of<'a>(stored: impl IntoIterator<Item = &'a Value>) -> Self {
        let mut all = HashSet::new();
        stored.into_iter().for_each(|v| walk(v, &mut |key, text| _ = all.insert((key.to_string(), text.to_string()))));
        Before(all)
    }
    /// `key` is a language, or the name of a list.
    pub fn had(&self, key: &str, text: &str) -> bool {
        self.0.contains(&(key.to_string(), text.to_string()))
    }
}

/// For the audit log: things are told apart by their ids or places, so that a changed word is one short line of it and
/// not two copies of the whole page.
pub(crate) fn for_log(stored: Option<&Value>) -> Value {
    match stored {
        None => Value::Null,
        Some(Value::Object(all)) => all.iter().map(|(k, v)| (k.clone(), for_log(Some(v)))).collect::<Map<_, _>>().into(),
        Some(Value::Array(all)) if all.iter().any(Value::is_object) => {
            let key = |n: usize, v: &Value| v["id"].as_str().map_or_else(|| n.to_string(), str::to_string);
            let mut out: Map<String, Value> = all.iter().enumerate().map(|(n, v)| (key(n, v), for_log(Some(v)))).collect();
            let order: Vec<Value> = all.iter().filter_map(|v| v.pointer("/content/kind").cloned()).collect();
            if !order.is_empty() {
                out.insert("order".into(), json!(order));
            }
            out.into()
        }
        Some(v) => v.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_not_known_is_left_out() {
        let id = Uuid::now_v7();
        let text = json!({ "id": id, "content": { "kind": "text", "html": { "uk": "x" } } });
        let video = json!({ "id": id, "content": { "kind": "video", "poster_media_id": id } });
        let (all, unread) = slots(json!({ "main": [video, text], "strange": 5 }));
        assert_eq!((all["main"].len(), unread), (1, 1));
        assert_eq!(pictures(&json!({ "main": [video] })).into_iter().collect::<Vec<_>>(), [id]);
        assert_eq!(slots(json!("x")).1, 1);

        let home = json!({ "target": { "kind": "home" } });
        let new = json!({ "target": { "kind": "brand", "id": id }, "children": [home] });
        let (all, unread) = lines(json!([new, { "target": { "kind": "home" }, "children": [home, new] }]));
        assert_eq!((all.len(), all[0].children.len(), unread), (1, 1, 2));
        assert!(lines(json!(null)).0.is_empty());
    }

    #[test]
    fn the_log_says_what_has_changed_and_no_more() {
        let block = |id: &str, words: &str| json!({ "id": id, "content": { "kind": "text", "html": { "uk": words } } });
        let long = "x".repeat(50_000);
        let old = json!({ "main": [block("a", &long), block("b", "old")] });
        let new = json!({ "main": [block("c", "third"), block("a", &long), block("b", "new")] });
        let d = crate::catalog::diff(&for_log(Some(&old)), &for_log(Some(&new)));
        assert_eq!(d.keys().collect::<Vec<_>>(), ["main.b.content.html.uk", "main.c", "main.order"]);
        assert!(Value::Object(d).to_string().len() < 600);
    }
}
