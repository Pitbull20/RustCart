//! A letter for those whose mail program shows no HTML. Only for what templates of letters make: it is not a parser of
//! whatever may come from outside.

/// In one line: for a subject.
pub fn line(html: &str) -> String {
    text(html).split_whitespace().collect::<Vec<_>>().join(" ")
}
/// Rows and paragraphs become lines, a link is followed by its address.
pub fn text(html: &str) -> String {
    let (mut out, mut rest, mut link) = (String::new(), html, None::<String>);
    while let Some(at) = rest.find('<') {
        words(&mut out, &rest[..at]);
        let Some(end) = rest[at..].find('>').map(|n| at + n) else { break };
        let tag = &rest[at + 1..end];
        rest = &rest[end + 1..];
        let name = tag.trim_start_matches('/').split([' ', '\n', '/']).next().unwrap_or_default().to_lowercase();
        match (name.as_str(), tag.starts_with('/')) {
            ("head" | "style" | "title", false) => {
                let over = format!("</{name}>");
                rest = rest.find(&over).map_or("", |n| &rest[n + over.len()..]);
            }
            ("a", false) => link = attribute(tag, "href"),
            ("a", true) => {
                // An address that is its own text is not said twice.
                if let Some(l) = link.take().filter(|l| !out.trim_end().ends_with(l.as_str())) {
                    words(&mut out, &format!(" {l} "));
                }
            }
            ("td" | "th", true) => words(&mut out, " "),
            ("br" | "tr" | "li", _) => line_ends(&mut out, 1),
            ("p" | "h1" | "h2" | "h3" | "table" | "ul" | "div" | "hr", _) => line_ends(&mut out, 2),
            _ => {}
        }
    }
    words(&mut out, rest);
    let out: Vec<&str> = out.lines().map(str::trim_end).collect();
    out.join("\n").trim().to_string() + "\n"
}
/// Spaces mean nothing in HTML, and one of them is enough.
fn words(out: &mut String, html: &str) {
    for (n, w) in html.split([' ', '\n', '\t', '\r']).enumerate() {
        if n > 0 && !out.is_empty() && !out.ends_with([' ', '\n']) {
            out.push(' ');
        }
        out.push_str(&unescape(w));
    }
}
fn line_ends(out: &mut String, n: usize) {
    while out.ends_with(' ') {
        out.pop();
    }
    let there = out.len() - out.trim_end_matches('\n').len();
    if !out.is_empty() {
        out.extend(std::iter::repeat_n('\n', n.saturating_sub(there)));
    }
}
fn attribute(tag: &str, name: &str) -> Option<String> {
    let value = tag.split_once(&format!("{name}=\""))?.1;
    Some(unescape(value.split('"').next()?))
}
fn unescape(text: &str) -> String {
    // `&amp;` goes last: `&amp;lt;` is `&lt;` and not `<`.
    let pairs =
        [("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&#39;", "'"), ("&#x27;", "'"), ("&#x2f;", "/"), ("&nbsp;", " "), ("&amp;", "&")];
    if text.contains('&') { pairs.iter().fold(text.to_string(), |t, (from, to)| t.replace(from, to)) } else { text.into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_letter_without_html() {
        let html = "<html><head><title>x</title><style>p > a { color: red }</style></head><body>
            <h1>Дякуємо,   Олена!</h1><p>Замовлення &amp; чек:<br>1001</p>
            <table><tr><td>Чашка</td><td>2 × 149,90\u{a0}₴</td></tr>
            <tr><td>Лампа &lt;b&gt;</td><td>59,90\u{a0}₴</td></tr></table>
            <p><a href=\"https://shop.example/checkout/1?a=1&amp;b=2\">Подивитися</a></p><p><a href=\"https://x.example\">https://x.example</a></p></body></html>";
        assert_eq!(
            text(html),
            "Дякуємо, Олена!\n\nЗамовлення & чек:\n1001\n\nЧашка 2 × 149,90\u{a0}₴\nЛампа <b> 59,90\u{a0}₴\n\nПодивитися https://shop.example/checkout/1?a=1&b=2\n\nhttps://x.example\n"
        );
        assert_eq!(line(" Замовлення\n  1001 &#39;нове&#39; "), "Замовлення 1001 'нове'");
        assert_eq!(unescape("&amp;lt;"), "&lt;");
    }
}
