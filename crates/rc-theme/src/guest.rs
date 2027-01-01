//! Templates of modules. The code of a module works in a sandbox, and its templates are shown by the shop itself, so
//! they get a language of their own: a small part of Jinja that cannot take more memory or time than the page has.
//!
//! What is allowed is listed here, and everything else is refused when the module is being installed. The danger is not
//! only in loops: `{% set b = a ~ a %}` thirty times in a row is a gigabyte.

use crate::texts::{Limits, Texts};
use crate::{BadText, OfGuest, OwnWords, ThemeError, depth, formats, syntax, texts_of, write};
use minijinja::machinery::ast::{BinOpKind, CallArg, Expr, ForLoop, Stmt};
use minijinja::machinery::parse;
use minijinja::value::{Serde, Value};
use minijinja::{AutoEscape, Environment, UndefinedBehavior, context, filters, tests as checks};
use serde::Serialize;
use std::collections::BTreeMap;
use std::io;
use std::sync::Arc;

const FUEL: u64 = 100_000;
/// Of one block.
const MOST_HTML: usize = 256 << 10;
const FILTERS: &[&str] = &["money", "number", "date", "sign", "length", "first", "last", "default", "upper", "lower"];
const TESTS: &[&str] = &["defined", "undefined", "none", "odd", "even"];

/// Templates and texts of one module.
pub struct Guest {
    env: Environment<'static>,
    texts: Arc<Texts>,
}
impl Guest {
    /// `templates` by their names: `faq.html`; `locales` by languages.
    pub fn build(templates: &BTreeMap<String, String>, locales: &BTreeMap<String, String>) -> Result<Self, ThemeError> {
        let mut env = Environment::empty();
        env.set_undefined_behavior(UndefinedBehavior::Strict);
        env.set_auto_escape_callback(|_| AutoEscape::Html);
        env.set_formatter(write);
        env.set_fuel(Some(FUEL));
        env.set_recursion_limit(20);
        env.set_syntax(syntax()?);
        for (name, source) in templates {
            check(name, source).map_err(|e| ThemeError::Guest(format!("templates/{name}: {e}")))?;
            env.add_template_owned(name.clone(), source.clone())?;
        }
        let texts = Arc::new(Texts::load(locales.iter().map(|(l, t)| (l.clone(), t.clone())))?);
        texts_of(&mut env, texts.clone(), Limits::GUEST);
        formats(&mut env);
        env.add_filter("length", filters::length);
        env.add_filter("first", filters::first);
        env.add_filter("last", filters::last);
        env.add_filter("default", filters::default);
        env.add_filter("upper", filters::upper);
        env.add_filter("lower", filters::lower);
        env.add_test("defined", checks::is_defined);
        env.add_test("undefined", checks::is_undefined);
        env.add_test("none", checks::is_none);
        env.add_test("odd", checks::is_odd);
        env.add_test("even", checks::is_even);
        Ok(Guest { env, texts })
    }
    pub fn has(&self, template: &str) -> bool {
        self.env.get_template(template).is_ok()
    }
    /// The model must have `locale`.
    pub fn render(&self, template: &str, model: &impl Serialize, words: Option<&Arc<OwnWords>>) -> Result<String, ThemeError> {
        let model = Value::from(Serde(model));
        let model = context! { of_guest => OfGuest::value(None, words), ..model };
        let mut out = Limited(Vec::new());
        self.env.get_template(template)?.render_captured_to(model, &mut out)?;
        String::from_utf8(out.0).map_err(|_| ThemeError::Guest(format!("templates/{template}: not a text")))
    }
    pub fn texts(&self, locale: &str) -> BTreeMap<&str, (&str, &str)> {
        self.texts.all(locale)
    }
    pub fn check_text(&self, key: &str, value: &str) -> Result<(), BadText> {
        self.texts.check(key, value)
    }
    pub(crate) fn shared(&self) -> Arc<Texts> {
        self.texts.clone()
    }
}

struct Limited(Vec<u8>);
impl io::Write for Limited {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if self.0.len() + data.len() > MOST_HTML {
            return Err(io::Error::other(format!("the block is larger than {} KB", MOST_HTML >> 10)));
        }
        self.0.extend_from_slice(data);
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

// ---------- What a template may consist of ----------

type Checked = Result<(), String>;

fn check(name: &str, source: &str) -> Checked {
    if source.len() > 64 << 10 {
        return Err("larger than 64 KB".into());
    }
    let syntax = syntax().map_err(|e| e.to_string())?;
    depth::check(source, &syntax)?;
    let tree = parse(source, name, syntax).map_err(|e| e.to_string())?;
    let Stmt::Template(t) = &tree else { return Err("not a template".into()) };
    body(&t.children)
}
fn body(all: &[Stmt<'_>]) -> Checked {
    all.iter().try_for_each(statement)
}
fn statement(s: &Stmt<'_>) -> Checked {
    match s {
        Stmt::EmitRaw(_) => Ok(()),
        Stmt::EmitExpr(e) => expression(&e.expr),
        Stmt::IfCond(i) => expression(&i.expr).and_then(|()| body(&i.true_body)).and_then(|()| body(&i.false_body)),
        Stmt::ForLoop(l) => for_loop(l),
        Stmt::Include(i) => match &i.name {
            Expr::Const(c) if c.value.as_str().is_some() => Ok(()),
            _ => Err("include needs a name in quotes".into()),
        },
        _ => Err("only {{ }}, if, for and include can be used here".into()),
    }
}
fn for_loop(l: &ForLoop<'_>) -> Checked {
    let plain = match &l.target {
        Expr::Var(_) => true,
        Expr::Tuple(t) => t.items.iter().all(|i| matches!(i, Expr::Var(_))),
        _ => false,
    };
    if l.recursive || !plain {
        return Err("a loop cannot call itself or take things apart".into());
    }
    expression(&l.iter)?;
    l.filter_expr.iter().try_for_each(expression)?;
    body(&l.body)?;
    body(&l.else_body)
}
fn expression(e: &Expr<'_>) -> Checked {
    let all = |of: &[&Expr<'_>]| of.iter().try_for_each(|e| expression(e));
    match e {
        Expr::Var(_) | Expr::Const(_) => Ok(()),
        Expr::GetAttr(g) => expression(&g.expr),
        Expr::GetItem(g) => all(&[&g.expr, &g.subscript_expr]),
        Expr::UnaryOp(u) => expression(&u.expr),
        Expr::IfExpr(i) => all(&[&i.test_expr, &i.true_expr]).and_then(|()| i.false_expr.iter().try_for_each(expression)),
        Expr::Compare(c) => expression(&c.expr).and_then(|()| c.ops.iter().try_for_each(|o| expression(&o.expr))),
        Expr::BinOp(b) => match b.op {
            BinOpKind::Eq | BinOpKind::Ne | BinOpKind::Lt | BinOpKind::Lte | BinOpKind::Gt | BinOpKind::Gte => all(&[&b.left, &b.right]),
            BinOpKind::ScAnd | BinOpKind::ScOr | BinOpKind::Sub | BinOpKind::Rem => all(&[&b.left, &b.right]),
            _ => Err("texts and numbers cannot be put together here: do it in the module or with t()".into()),
        },
        Expr::Filter(f) => {
            if !FILTERS.contains(&f.name) {
                return Err(format!("there is no filter {}, only {}", f.name, FILTERS.join(", ")));
            }
            f.expr.iter().try_for_each(expression)?;
            arguments(&f.args)
        }
        Expr::Test(t) => {
            if !TESTS.contains(&t.name) {
                return Err(format!("there is no test {}, only {}", t.name, TESTS.join(", ")));
            }
            expression(&t.expr)?;
            arguments(&t.args)
        }
        Expr::Call(c) => match &c.expr {
            Expr::Var(v) if v.id == "t" => arguments(&c.args),
            _ => Err("only t() can be called here".into()),
        },
        _ => Err("lists and slices cannot be made here: do it in the module".into()),
    }
}
fn arguments(all: &[CallArg<'_>]) -> Checked {
    all.iter().try_for_each(|a| match a {
        CallArg::Pos(e) | CallArg::Kwarg(_, e) => expression(e),
        CallArg::PosSplat(_) | CallArg::KwargSplat(_) => Err("arguments have to be named one by one".into()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn guest(template: &str) -> Result<Guest, ThemeError> {
        let texts =
            format!("hi = Hello, {{ $name }}!\nbig = {{$a}}{{$a}}{{$a}}\nlong = {}\nmany = {}", "x".repeat(4000), "{ long }".repeat(99));
        let locales = [("en".to_string(), texts)].into();
        Guest::build(&[("x.html".to_string(), template.to_string())].into(), &locales)
    }
    fn shown(template: &str) -> Result<String, ThemeError> {
        let big = "x".repeat(60_000);
        let model = json!({ "locale": "uk", "data": { "name": "<b>Оля</b>", "items": [1, 2, 3], "none": null, "big": big,
                            "many": vec![0; 5000], "price": { "amount": "1500", "currency": "UAH" } } });
        guest(template)?.render("x.html", &model, None)
    }

    #[test]
    fn ordinary_things_work() {
        let html = shown(
            "{% if data.items|length > 2 and data.name is defined %}<p>{{ t(\"hi\", name=data.name) }}</p>{% endif %}\
             {% for n in data.items if n is odd %}{{ loop.index }}:{{ n }}{% if not loop.last %}, {% endif %}{% endfor %} {{ data.price|money }}{{ data.none|default(\"\", true) }}",
        );
        assert_eq!(html.unwrap(), "<p>Hello, &lt;b&gt;Оля&lt;/b&gt;!</p>1:1, 2:3 1\u{a0}500\u{a0}₴");
    }

    #[test]
    fn whatever_grows_is_refused() {
        for bad in [
            "{% set a = data.name %}",
            "{% set a %}x{% endset %}",
            "{{ data.name ~ data.name }}",
            "{{ data.name + data.name }}",
            "{{ 'x' * 1000 }}",
            "{{ 2 ** 9999 }}",
            "{{ [data.items, data.items] }}",
            "{{ {'a': data.items} }}",
            "{{ data.name|replace('x', 'xx') }}",
            "{{ data.name|safe }}",
            "{% macro m() %}{% endmacro %}",
            "{% with a = 1 %}{% endwith %}",
            "{% filter upper %}{% endfilter %}",
            "{% autoescape false %}{{ data.name }}{% endautoescape %}",
            "{% include data.name %}",
            "{% extends 'x.html' %}",
            "{% import 'x.html' as x %}",
            "{% for x in range(9) %}{% endfor %}",
            "{% for x in data.items recursive %}{{ loop(x) }}{% endfor %}",
            "{{ loop.cycle(1) }}",
            "{{ data.name.split('b') }}",
            "{{ t(*data.items) }}",
            "{{ 'x'|unknown }}",
            "{% if %}",
        ] {
            assert!(guest(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_block_has_limits() {
        let began = std::time::Instant::now();
        for (bad, why) in [
            ("{% for x in data.many %}{{ data.big }}{% endfor %}", "larger than"),
            ("{% for x in data.many %}{% for y in data.many %}{% for z in data.many %}{% endfor %}{% endfor %}{% endfor %}", "OutOfFuel"),
            ("{% include 'x.html' %}", "recursion"),
            ("{% if t('big', a=data.big) %}{% endif %}", "longer than"),
            ("{% if t('many') %}{% endif %}", "longer than 16 KB"),
            ("{{ data.nema }}", "undefined"),
        ] {
            let e = format!("{:?}", shown(bad).unwrap_err());
            assert!(e.contains(why), "{bad}: {e}");
        }
        assert!(began.elapsed().as_secs() < 2, "{:?}", began.elapsed());
    }
}
