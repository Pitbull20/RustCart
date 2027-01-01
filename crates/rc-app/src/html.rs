//! Cleaning of HTML that comes from people, imports and modules.

use crate::catalog::invalid;
use crate::error::Result;
use ammonia::Builder;
use html5ever::interface::{ElementFlags, NodeOrText, QuirksMode, Tracer, TreeSink};
use html5ever::tendril::{StrTendril, TendrilSink};
use html5ever::{Attribute, ParseOpts, QualName, local_name, ns, parse_fragment};
use std::borrow::Cow;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::LazyLock;

/// Before cleaning and after it.
const MAX_HTML: usize = 200_000;
const MAX_HTML_OF_MODULE: usize = 512 << 10;
const SCHEMES: [&str; 4] = ["https", "http", "mailto", "tel"];

/// Descriptions come from people, imports and integrations, and are shown to customers as they are. Scripts,
/// frames, styles and handlers are removed once, when it is written.
pub(crate) fn html(field: impl Into<String>, v: &str) -> Result<String> {
    static CLEANER: LazyLock<Builder<'static>> = LazyLock::new(|| {
        let mut b = Builder::default();
        b.url_schemes(SCHEMES.into());
        b
    });
    let long = |field| invalid("too_long", field, format!("up to {} KB", MAX_HTML / 1000));
    let field = field.into();
    if v.len() > MAX_HTML {
        return Err(long(field));
    }
    let v = v.replace('\0', "");
    if let Err(why) = measure(&v, 20_000) {
        return Err(invalid("too_complex", field, why));
    }
    let clean = CLEANER.clean(&v).to_string().trim().to_string();
    if clean.len() > MAX_HTML {
        return Err(long(field));
    }
    // An editor leaves an empty paragraph where a person sees nothing.
    let empty = !clean.contains("<img") && Builder::empty().clean(&clean).to_string().replace("&nbsp;", "").trim().is_empty();
    Ok(if empty { String::new() } else { clean })
}

/// The same for a block of a module. It is shown by a template, so it has classes of the theme and no other style, and
/// nothing by which scripts of the page would take it for their own.
pub(crate) fn html_of_module(v: &str) -> Result<String, String> {
    static CLEANER: LazyLock<Builder<'static>> = LazyLock::new(|| {
        let mut b = Builder::default();
        b.url_schemes(SCHEMES.into())
            .add_tags(["section", "header", "footer", "picture", "source"])
            .add_generic_attributes(["class", "role", "dir"])
            .add_generic_attribute_prefixes(["aria-"])
            .add_tag_attributes("img", ["srcset", "sizes", "loading", "decoding"])
            .add_tag_attributes("source", ["srcset", "sizes", "media", "type"])
            .add_tag_attributes("details", ["open"]);
        b
    });
    let v = v.replace('\0', "");
    measure(&v, 5_000)?;
    let clean = CLEANER.clean(&v).to_string().trim().to_string();
    if clean.len() > MAX_HTML_OF_MODULE {
        return Err(format!("the block is larger than {} KB", MAX_HTML_OF_MODULE >> 10));
    }
    Ok(clean)
}

// ---------- How much work it is ----------

/// Of tags that are open at the same time. For every tag the parser looks through all of them.
const MOST_OPEN: usize = 100;
/// Of names and values of attributes, in all elements together.
const MOST_ATTRIBUTES: usize = 1 << 20;
/// Small, because what is over the limit is noticed only at its end.
const PART: usize = 512;

/// A short text can be a huge page: a tag that nobody has closed is opened anew in every paragraph, together with its
/// attributes. Nobody can tell it by looking at the text, so it goes through the same parser that the cleaner uses,
/// without making anything, until one of the limits is reached.
fn measure(v: &str, most_elements: usize) -> Result<(), String> {
    let context = QualName::new(None, ns!(html), local_name!("div"));
    let mut parser = parse_fragment(Work::default(), ParseOpts::default(), context, vec![], false);
    let mut rest = v;
    while !rest.is_empty() {
        let (part, next) = rest.split_at(rest.floor_char_boundary(PART.min(rest.len())));
        rest = next;
        parser.process(StrTendril::from_slice(part));
        let builder = &parser.tokenizer.sink;
        let open = Open::default();
        builder.trace_handles(&open);
        if open.0.get() > MOST_OPEN {
            return Err(format!("more than {MOST_OPEN} tags are open at the same time"));
        }
        if builder.sink.elements.get() > most_elements {
            return Err(format!("more than {most_elements} tags, with those that are opened again because nobody has closed them"));
        }
        if builder.sink.attributes.get() > MOST_ATTRIBUTES {
            return Err(format!("more than {} KB of attributes", MOST_ATTRIBUTES >> 10));
        }
    }
    Ok(())
}

/// What is open, and what will be opened again.
#[derive(Default)]
struct Open(Cell<usize>);
impl Tracer for Open {
    type Handle = Rc<Node>;
    fn trace_handle(&self, _: &Rc<Node>) {
        self.0.set(self.0.get() + 1);
    }
}

struct Node {
    name: QualName,
    mathml_annotation_xml_integration_point: bool,
}
/// A tree that is counted and not kept. The parser asks it only what an element is called.
#[derive(Default)]
struct Work {
    elements: Cell<usize>,
    attributes: Cell<usize>,
}
impl Work {
    fn nameless() -> Rc<Node> {
        Rc::new(Node { name: QualName::new(None, ns!(), local_name!("")), mathml_annotation_xml_integration_point: false })
    }
}
impl TreeSink for Work {
    type Handle = Rc<Node>;
    type Output = ();
    type ElemName<'a> = &'a QualName;

    fn finish(self) {}
    fn parse_error(&self, _: Cow<'static, str>) {}
    fn get_document(&self) -> Rc<Node> {
        Self::nameless()
    }
    fn elem_name<'a>(&'a self, target: &'a Rc<Node>) -> &'a QualName {
        &target.name
    }
    fn create_element(&self, name: QualName, attrs: Vec<Attribute>, flags: ElementFlags) -> Rc<Node> {
        let size: usize = attrs.iter().map(|a| a.name.local.len() + a.value.len() + 4).sum();
        self.elements.set(self.elements.get() + 1);
        self.attributes.set(self.attributes.get() + size);
        Rc::new(Node { name, mathml_annotation_xml_integration_point: flags.mathml_annotation_xml_integration_point })
    }
    fn create_comment(&self, _: StrTendril) -> Rc<Node> {
        Self::nameless()
    }
    fn create_pi(&self, _: StrTendril, _: StrTendril) -> Rc<Node> {
        Self::nameless()
    }
    fn append(&self, _: &Rc<Node>, _: NodeOrText<Rc<Node>>) {}
    fn append_based_on_parent_node(&self, _: &Rc<Node>, _: &Rc<Node>, _: NodeOrText<Rc<Node>>) {}
    fn append_doctype_to_document(&self, _: StrTendril, _: StrTendril, _: StrTendril) {}
    fn get_template_contents(&self, target: &Rc<Node>) -> Rc<Node> {
        target.clone()
    }
    fn same_node(&self, x: &Rc<Node>, y: &Rc<Node>) -> bool {
        Rc::ptr_eq(x, y)
    }
    fn set_quirks_mode(&self, _: QuirksMode) {}
    fn append_before_sibling(&self, _: &Rc<Node>, _: NodeOrText<Rc<Node>>) {}
    fn add_attrs_if_missing(&self, _: &Rc<Node>, _: Vec<Attribute>) {}
    fn remove_from_parent(&self, _: &Rc<Node>) {}
    fn reparent_children(&self, _: &Rc<Node>, _: &Rc<Node>) {}
    fn is_mathml_annotation_xml_integration_point(&self, node: &Rc<Node>) -> bool {
        node.mathml_annotation_xml_integration_point
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt::Write;
    use std::time::{Duration, Instant};

    #[test]
    fn descriptions_lose_everything_that_runs() {
        let clean = |s: &str| html("x", s).unwrap();
        assert_eq!(clean("<p onclick=\"evil()\">Hi<script>evil()</script></p>"), "<p>Hi</p>");
        assert_eq!(clean("<img src=\"/files/1\" onerror=\"evil()\" alt=\"x\">"), "<img src=\"/files/1\" alt=\"x\">");
        assert!(!clean("<a href=\"javascript:evil()\">x</a>").contains("javascript"));
        assert!(!clean("<iframe src=\"https://evil.example\"></iframe><style>*{}</style>").contains('<'));
        assert_eq!(clean("<p>&nbsp;</p><p><br></p>"), "", "what looks empty is empty");
        assert_eq!(clean("  <p>x</p>\n"), "<p>x</p>", "otherwise saving the same again would be a change");
        assert!(html("x", &"x".repeat(MAX_HTML + 1)).is_err());
        assert!(html("x", &"<div>".repeat(5000)).is_err() && html("x", &"<ul><li>".repeat(500)).is_err());
        assert!(html("x", &"<p>старий опис без закритих тегів<br>".repeat(500)).is_ok());
    }

    #[test]
    fn untidy_texts_are_still_texts() {
        let paragraph = "<div class=\"a\"><p>x <b>y</b> <i>z</i><br><img src='/files/1'><ul><li>1<li>2</ul></div>";
        for good in [
            paragraph.repeat(500),
            "<table><tr><td><div><span>1</span></div></td><td>2</table>".repeat(300),
            "<div><span>forgotten</div>".repeat(500),
            "<li><span>forgotten</li>".repeat(500),
            "<p><b>forgotten</p>".repeat(500),
            "<dl><dt>x<dd>y<dt>z<dd>w</dl>".repeat(500),
            "<h2>x</h2><p>old <font color=red>page</font><p>again".repeat(500),
            "<noscript><img src=x></noscript><img data-src=x>".repeat(200),
            "a < b and c > d ".repeat(1000),
            "Довгий текст без жодного тега. ".repeat(3000),
        ] {
            let done = html("x", &good);
            assert!(done.is_ok(), "{}: {:?}", good.chars().take(60).collect::<String>(), done.err());
            let clean = done.unwrap();
            assert_eq!(html("x", &clean).unwrap(), clean, "it can be saved again");
        }
    }

    /// Cleans what has passed, as both kinds of texts. It must be quick and small whatever it is.
    fn cheap(bad: &str) -> bool {
        let began = Instant::now();
        let (a, b) = (html("x", bad), html_of_module(bad));
        let shown = || bad.chars().take(200).collect::<String>();
        // A debug build in a crowd of other tests: a release one is twenty times faster.
        assert!(began.elapsed() < Duration::from_secs(6), "{:?}: {}", began.elapsed(), shown());
        let size = a.as_ref().map_or(0, String::len).max(b.as_ref().map_or(0, String::len));
        assert!(size <= MAX_HTML_OF_MODULE, "{size}: {}", shown());
        a.is_ok()
    }

    /// Each of these has once gone around a limit, or could have.
    #[test]
    fn nobody_makes_the_cleaner_work_for_long() {
        let whole = |part: &str| part.repeat(190_000 / part.len());
        for deep in
            ["<div>", "<\0div>", "<div></x>", "<div></p>", "<div title=\"</div>\">", "<b><div></b>", "<x-y>", "<li><dd>", "<li><dt>"]
        {
            assert!(!cheap(&whole(deep)), "{deep}");
        }
        // Some of these are not deep at all. It is enough that none is expensive.
        for part in [
            "<div><!-- </div> -->",
            "<div><textarea></div></textarea>",
            "<div><style></div></style>",
            "<div><table><td></div>",
            "<div><button></div>",
            "<div><object></div>",
            "<span><div></span>",
            "<svg><style><div></style></div>",
            "<select><title></select><div></title></div>",
            "<math><mtext><div></mtext></div>",
            "<table><div>",
            "<template><div>",
            "<ruby><rt><rp>",
        ] {
            cheap(&whole(part));
        }
        cheap(&format!("<svg>{}{}", "<td>".repeat(25_000), "</x>".repeat(20_000)));
        cheap(&format!("<svg>{}{}", "<g>".repeat(90), "<path/>".repeat(20_000)));
        cheap(&whole("&"));
        cheap(&whole("<a href=x>x</a>"));
        cheap(&format!("<p {}>", (0..30_000).map(|n| format!(" a{n}")).collect::<String>()));
        for (left_open, title) in [(99, 1850), (90, 100), (50, 30), (40, 2000), (3, 50_000)] {
            let mut bad = String::from("<p>");
            for n in 0..left_open {
                let _ = write!(bad, "<b title=\"{n}{}\" class=\"{n}{}\">", "x".repeat(title), "y".repeat(title));
            }
            bad.truncate(150_000);
            cheap(&(bad + &"<p>x".repeat(10_000)));
        }
    }

    /// Whoever looks for a way around tries everything. So does this, and always in the same order.
    #[test]
    fn no_mix_of_tags_is_expensive() {
        let parts = [
            "<div>",
            "</div>",
            "<p>",
            "</p>",
            "<li>",
            "<dd>",
            "<dt>",
            "<b id=1>",
            "<b id=2>",
            "<i>",
            "</b>",
            "</i>",
            "<a href=x>",
            "</a>",
            "<table>",
            "<tr>",
            "<td>",
            "</table>",
            "<select>",
            "<option>",
            "</select>",
            "<svg>",
            "</svg>",
            "<math>",
            "<mtext>",
            "<annotation-xml>",
            "<template>",
            "</template>",
            "<button>",
            "<object>",
            "</object>",
            "<h1>",
            "</h2>",
            "<form>",
            "</form>",
            "<ul>",
            "</ul>",
            "<nobr>",
            "<font size=1>",
            "<ruby>",
            "<rt>",
            "<caption>",
            "<colgroup>",
            "<body class=x>",
            "<frameset>",
            "<title>",
            "</title>",
            "x",
            "<br>",
            "</br>",
            "</x>",
            "<foreignObject>",
            "<dialog>",
            "<summary>",
        ];
        let mut seed = 7u64;
        let mut next = |below: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % below as u64) as usize
        };
        for _ in 0..150 {
            let few: Vec<&str> = (0..1 + next(5)).map(|_| parts[next(parts.len())]).collect();
            let begin: String = (0..next(60)).map(|_| parts[next(parts.len())]).collect();
            let all = few.concat();
            cheap(&(begin + &all.repeat(60_000 / all.len())));
        }
    }
}
