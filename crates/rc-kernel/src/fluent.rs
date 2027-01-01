//! A guard before the parser of Fluent.

/// Real texts have a few braces, and a choice of plurals with values has a dozen.
const MOST: usize = 100;

/// Whether something in this file may be nested deeper than the parser can go: it calls itself for every brace and
/// never asks how deep it is, and when the stack ends, so does the whole program.
///
/// Only what opens is counted, and nothing is subtracted: a closing brace inside of quotes closes nothing, and
/// telling them apart would need a parser as well. The count begins anew where an entry begins, because `key =`
/// cannot stand inside of a brace.
pub fn too_deep(source: &str) -> bool {
    let mut open = 0;
    source.lines().any(|line| {
        if begins(line) {
            open = 0;
        }
        for b in line.bytes() {
            // Until the first brace a bracket is only a sign of the text.
            open += usize::from(b == b'{' || (b == b'(' && open > 0));
        }
        open > MOST
    })
}
/// Bytes of the longest entry. One text may take another one inside, a hundred times in all, so a small file can make
/// a huge text if its entries are large. Comments are not a part of them.
pub fn longest(source: &str) -> usize {
    let (mut most, mut now) = (0, 0);
    for line in source.lines().filter(|l| !l.starts_with('#')) {
        now = if begins(line) { 0 } else { now } + line.len() + 1;
        most = most.max(now);
    }
    most
}
/// How many of them there are. In memory the shortest one takes half a kilobyte.
pub fn entries(source: &str) -> usize {
    source.lines().filter(|l| begins(l)).count()
}
fn begins(line: &str) -> bool {
    let id = line.strip_prefix('-').unwrap_or(line);
    let rest = id.trim_start_matches(|c: char| c.is_ascii_alphanumeric() || "-_".contains(c));
    id.starts_with(|c: char| c.is_ascii_alphabetic()) && rest.trim_start_matches(' ').starts_with('=')
}

#[cfg(test)]
mod tests {
    use super::{entries, longest, too_deep};

    #[test]
    fn an_entry_ends_where_another_one_begins() {
        assert_eq!(longest("a = 1\nbcd = 234\n  more\ne = 5"), "bcd = 234\n  more\n".len());
        assert_eq!(entries("a = 1\n# x = 2\n-bcd = 234\n  more = 1\ne=5"), 3);
        assert_eq!((longest(""), longest("# who has written this\n## and when\na = 1")), (0, 6));
    }

    #[test]
    fn depth_is_never_underestimated() {
        let many = |part: &str, n: usize| part.repeat(n);
        assert!(!too_deep(&many("key = { $a } (b) { $c ->\n    [one] { $d }\n   *[other] { FUN($e) }\n }\n", 1000)));
        assert!(too_deep(&format!("a = {}", many("{", 101))));
        assert!(too_deep(&format!("a = {}", many("{ A(\"}}}\", ", 60))), "what closes in quotes does not count");
        assert!(too_deep(&format!("a = {}", many("{\n", 101))) && too_deep(&format!("a = {{ {}", many("A(\n", 101))));
        assert!(!too_deep(&format!("a = {}", many(":( ", 500))), "sad, but a text");
        assert!(!too_deep(&format!("a = {}\nb = {}", many("{", 90), many("{", 90))), "two entries are two entries");
    }
}
