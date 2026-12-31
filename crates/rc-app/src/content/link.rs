//! Where a line of a menu or a picture in a banner leads to.

use crate::catalog::invalid;
use crate::error::Result;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Things are kept by their ids, so nothing breaks when an address or a name changes.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum LinkTarget {
    Home,
    Category {
        id: Uuid,
    },
    Product {
        id: Uuid,
    },
    Page {
        id: Uuid,
    },
    /// Another site, a phone, a mailbox, or a path inside of the shop.
    Url {
        url: String,
    },
}
impl LinkTarget {
    pub(crate) fn id(&self) -> Option<Uuid> {
        match self {
            LinkTarget::Category { id } | LinkTarget::Product { id } | LinkTarget::Page { id } => Some(*id),
            LinkTarget::Home | LinkTarget::Url { .. } => None,
        }
    }
    /// The same with the address tidied up. Whether a thing exists is not checked: it may be deleted a minute later
    /// anyway, and then the link disappears by itself.
    pub(crate) fn checked(&self, field: &str) -> Result<Self> {
        match self {
            LinkTarget::Url { url } => Ok(LinkTarget::Url { url: address(&format!("{field}.url"), url)? }),
            other => Ok(other.clone()),
        }
    }
}

const MAX: usize = 2000;
/// What a browser would run as a program must not get into a link, and what looks like a path must stay in the shop.
fn address(field: &str, typed: &str) -> Result<String> {
    let bad = || invalid("bad_link", field, "for example https://example.com, /delivery, mailto:me@example.com or tel:+380441234567");
    let v = typed.trim();
    // Browsers drop tabs and line breaks inside of an address, so `java\nscript:` would become a program again.
    if v.is_empty() || v.len() > MAX || v.chars().any(|c| c.is_control() || c.is_whitespace() || c == '\\') {
        return Err(bad());
    }
    if v.starts_with('/') {
        return if v.starts_with("//") { Err(bad()) } else { Ok(v.into()) };
    }
    let (scheme, rest) = v.split_once(':').ok_or_else(bad)?;
    let good = match scheme.to_ascii_lowercase().as_str() {
        // `https:evil` is a complete address for a browser, and a mistake for a person.
        "http" | "https" => {
            rest.starts_with("//") && url::Url::parse(v).is_ok_and(|u| u.has_host() && u.username().is_empty() && u.password().is_none())
        }
        "mailto" | "tel" => !rest.is_empty(),
        _ => false,
    };
    if good { Ok(v.into()) } else { Err(bad()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_lead_only_where_they_seem_to() {
        for good in [
            "https://example.com/x?y=1#z",
            "HTTP://example.com",
            "/delivery",
            "/",
            "/en/x?a=b",
            "mailto:a@example.com",
            "tel:+380441234567",
        ] {
            assert_eq!(address("x", &format!(" {good} ")).unwrap(), good);
        }
        for bad in [
            "",
            "example.com",
            "javascript:alert(1)",
            "JavaScript:alert(1)",
            "java\nscript:alert(1)",
            "data:text/html,x",
            "//evil.example",
            "/\\evil.example",
            "https://",
            "https:evil",
            "https://shop.example@evil.example/",
            "ftp://example.com",
            "tel:",
            "vbscript:x",
        ] {
            assert!(address("x", bad).is_err(), "{bad}");
        }
        assert!(address("x", &format!("/{}", "x".repeat(MAX))).is_err());
    }
}
