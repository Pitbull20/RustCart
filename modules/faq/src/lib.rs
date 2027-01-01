//! Questions and answers: a block for pages of the storefront.

use rustcart_sdk::blocks::{BlockOutput, StorefrontBlock, show};
use rustcart_sdk::{CallContext, Lifecycle, Result, module};

struct Faq;
module!(Faq: storefront_block);
impl Lifecycle for Faq {}

#[derive(serde::Deserialize)]
struct Settings {
    #[serde(default)]
    title: String,
    items: Vec<Item>,
}
#[derive(serde::Deserialize)]
struct Item {
    question: String,
    answer: String,
}
#[derive(serde::Serialize)]
struct Data {
    title: String,
    items: Vec<Shown>,
}
#[derive(serde::Serialize)]
struct Shown {
    question: String,
    /// Paragraphs: a template cannot take texts apart.
    answer: Vec<String>,
}

impl StorefrontBlock for Faq {
    fn render(_ctx: CallContext, _block: String, settings: String, _page: String) -> Result<BlockOutput> {
        let s: Settings = serde_json::from_str(&settings)?;
        let lines = |text: &str| text.lines().map(str::trim).filter(|l| !l.is_empty()).map(Into::into).collect();
        let items = s.items.iter().map(|i| Shown { question: i.question.trim().into(), answer: lines(&i.answer) }).collect();
        // Everything comes from the settings of the block, and new ones are asked for anew.
        show("faq.html", &Data { title: s.title.trim().into(), items }, 24 * 3600)
    }
}
