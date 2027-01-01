//! How deep a template is. Its parser asks only about brackets and blocks. Everything else goes on for as long as it is
//! written, `a-a-a-a`, and makes a tree of the same depth, which is then walked by calling oneself. When the stack
//! ends, so does the whole program.

use minijinja::machinery::{Token, tokenize};
use minijinja::syntax::SyntaxConfig;

/// Words and signs between one pair of `{{ }}` or `{% %}`. A list may be as long as it likes, it makes nothing deeper.
const MOST_TOKENS: usize = 500;
/// In one file. Every next one is inside of the one before it.
const MOST_ELIFS: usize = 100;

pub fn check(source: &str, syntax: &SyntaxConfig) -> Result<(), String> {
    let (mut inside, mut elifs, mut begins) = (0, 0, false);
    // The parser will tell what is wrong with the rest, and it gets no further than this.
    for (token, at) in tokenize(source, false, syntax.clone()).map_while(Result::ok) {
        let line = at.start_line;
        match token {
            Token::TemplateData(_) | Token::Comma | Token::Colon => continue,
            Token::Str(_) | Token::String(_) | Token::Int(_) | Token::Int128(_) | Token::Float(_) => continue,
            Token::VariableStart | Token::BlockStart => inside = 0,
            Token::Ident("elif") if begins => elifs += 1,
            _ => inside += 1,
        }
        begins = matches!(token, Token::BlockStart);
        if inside > MOST_TOKENS {
            return Err(format!("line {line}: an expression is longer than {MOST_TOKENS} words and signs"));
        }
        if elifs > MOST_ELIFS {
            return Err(format!("line {line}: more than {MOST_ELIFS} elif in one file"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::{Guest, Layer, STANDARD, Theme, files};
    use std::collections::BTreeMap;

    fn guest(t: &str) -> Result<(), String> {
        let all = BTreeMap::from([("x.html".to_string(), t.to_string())]);
        Guest::build(&all, &BTreeMap::new()).map(drop).map_err(|e| e.to_string())
    }
    fn theme(t: &str) -> Result<(), String> {
        let mut all = files::standard();
        all.insert("pages/x.html".into(), t.as_bytes().to_vec().into());
        Theme::build(&[Layer { code: STANDARD.into(), files: all }]).map(drop).map_err(|e| e.to_string())
    }

    /// On a stack of the size that a request has. If one of these gets through, there is no failure: the tests end.
    #[test]
    fn nothing_is_deeper_than_the_stack() {
        let all = || {
            let n = 30_000;
            for bad in [
                format!("{{{{ a{} }}}}", "-a".repeat(n)),
                format!("{{{{ a{} }}}}", ".a".repeat(n)),
                format!("{{{{ a{} }}}}", "|last".repeat(n)),
                format!("{{{{ a{} }}}}", " or a".repeat(n)),
                format!("{{{{ a{} }}}}", "[0]".repeat(n)),
                format!("{{{{ {}a }}}}", "not ".repeat(n)),
                format!("{{{{ {}a }}}}", "- ".repeat(n)),
                format!("{{{{ {}a }}}}", "(".repeat(n)),
                format!("{{{{ a{} }}}}", " if a else a".repeat(n)),
                format!("{{% if a %}}{}{{% endif %}}", "{% elif a %}".repeat(n)),
                format!("{{% if a %}}{}{{% endif %}}", "{%- elif a -%}".repeat(n)),
                format!("{{% raw %}}{{% endraw %}}{{{{ a{} }}}}", "-a".repeat(n)),
                "{% if a %}".repeat(n),
                "{% for a in a %}".repeat(n),
            ] {
                assert!(guest(&bad).is_err() && theme(&bad).is_err(), "{}", &bad[..40]);
            }
            let words: String = (0..2000).map(|n| format!("\"k{n}\": \"v\", ")).collect();
            assert_eq!(theme(&format!("{{% set words = {{{words}}} %}}")), Ok(()), "a dictionary is flat");
            // The deepest that is allowed, in all ways at once.
            let worst = |sign: &str, words: usize| {
                let deep = format!("{{{{ a{} }}}}", sign.repeat(450 / words));
                let chain = format!("{{% if a %}}{}{deep}{{% endif %}}", "{% elif a %}".repeat(99));
                "{% if a %}".repeat(140) + &chain + &"{% endif %}".repeat(140)
            };
            for sign in ["-a", " or a"] {
                assert_eq!((guest(&worst(sign, 2)), theme(&worst(sign, 2))), (Ok(()), Ok(())), "{sign}");
            }
        };
        std::thread::Builder::new().stack_size(2 << 20).spawn(all).unwrap().join().unwrap();
    }
}
