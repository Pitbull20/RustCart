//! From bytes of a file to lines that are ready to be applied, with everything that is wrong in them.

use super::explain;
use crate::catalog::Languages;
use crate::catalog::transfer::columns::{Cells, Column, HeaderCell};
use crate::error::{AppError, Result};
use serde_json::{Value, json};
use std::collections::HashSet;

const MAX_ROWS: usize = 300_000;
const MAX_COLUMNS: usize = 500;
/// A cell takes much more room in memory than in a file, and a file may consist of commas.
const MAX_CELLS: usize = 8_000_000;

/// A line that has been read. Cells are numbers of columns with texts, which is a tenth of what a map would take.
pub struct Line {
    pub line: i32,
    /// Equal for lines of one product.
    pub item: String,
    cells: Vec<(u16, Box<str>)>,
    pub error: Option<Value>,
}
pub struct Sheet {
    pub columns: Vec<HeaderCell>,
    pub lines: Vec<Line>,
}
impl Sheet {
    pub fn data(&self, line: &Line) -> Cells {
        let name = |n: u16| self.columns.get(usize::from(n)).and_then(|c| c.column.clone());
        line.cells.iter().filter_map(|(n, v)| Some((name(*n)?, v.to_string()))).collect()
    }
}

/// UTF-8, UTF-16, or the old Windows encoding that Excel still saves in.
fn decode(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xff, 0xfe]) {
        return encoding_rs::UTF_16LE.decode(bytes).0.into_owned();
    }
    if bytes.starts_with(&[0xfe, 0xff]) {
        return encoding_rs::UTF_16BE.decode(bytes).0.into_owned();
    }
    let text = String::from_utf8_lossy(bytes);
    // One damaged letter does not make the file old: in the old encoding almost no letter would look like UTF-8.
    let damaged = text.matches(char::REPLACEMENT_CHARACTER).count();
    let good = text.chars().filter(|c| !c.is_ascii() && *c != char::REPLACEMENT_CHARACTER).count();
    if damaged == 0 || bytes.starts_with(&[0xef, 0xbb, 0xbf]) || good > damaged * 4 {
        return text.trim_start_matches('\u{feff}').to_string();
    }
    encoding_rs::WINDOWS_1251.decode(bytes).0.into_owned()
}
/// The one that splits the header into the most parts.
fn delimiter(text: &str) -> u8 {
    let header = text.lines().next().unwrap_or_default();
    b",;\t".iter().copied().max_by_key(|d| header.bytes().filter(|b| b == d).count()).unwrap_or(b',')
}

pub fn read(bytes: &[u8], l: &Languages, currency: &str) -> Result<Sheet> {
    let bad = |detail: String| AppError::invalid("bad_table", "file", detail);
    let text = decode(bytes);
    let mut csv = csv::ReaderBuilder::new().delimiter(delimiter(&text)).flexible(true).has_headers(false).from_reader(text.as_bytes());
    let mut records = csv.records();
    let header = records.next().ok_or_else(|| bad("the file is empty".into()))?.map_err(|e| bad(e.to_string()))?;
    if header.len() > MAX_COLUMNS {
        return Err(AppError::invalid("too_many_columns", "file", format!("up to {MAX_COLUMNS} columns")));
    }
    let columns: Vec<HeaderCell> =
        header.iter().map(|t| HeaderCell { title: t.trim().chars().take(100).collect(), column: Column::parse(t, l, currency) }).collect();
    let known: Vec<&Column> = columns.iter().filter_map(|c| c.column.as_ref()).collect();
    if let Some(c) = known.iter().enumerate().find(|(n, c)| known[..*n].contains(c)) {
        return Err(AppError::invalid("same_column", "file", format!("two columns mean {}", c.1)));
    }
    if !known.contains(&&Column::Sku) && !known.iter().any(|c| matches!(c, Column::Name(_))) {
        return Err(AppError::invalid("no_key_column", "file", "there is neither sku nor name among the columns"));
    }
    let place = |c: &Column| columns.iter().position(|x| x.column.as_ref() == Some(c));
    let (sku_at, product_at) = (place(&Column::Sku), place(&Column::Product));

    let mut lines: Vec<Line> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    // A text with line breaks takes several lines of the file, but one of the spreadsheet.
    let breaks = |r: &csv::StringRecord| r.iter().map(|c| c.matches('\n').count() as u64).sum::<u64>();
    let (mut inside, mut cells_in_all, mut last_breaks) = (breaks(&header), 0, 0);
    for r in records {
        let r = r.map_err(|e| bad(e.to_string()))?;
        // The library skips empty lines without counting them in the position of the next record.
        let empty =
            |from: u64| text.as_bytes()[from as usize..].iter().take_while(|b| matches!(b, b'\r' | b'\n')).filter(|b| **b == b'\n').count();
        let line = r.position().map_or(0, |p| (p.line() + empty(p.byte()) as u64).saturating_sub(inside)) as i32;
        last_breaks = breaks(&r);
        inside += last_breaks;
        if r.iter().all(|c| c.trim().is_empty()) {
            continue;
        }
        if lines.len() == MAX_ROWS {
            return Err(AppError::invalid("too_many_rows", "file", format!("up to {MAX_ROWS} lines in one file")));
        }
        // `1299,90` without quotes has become two cells, and everything after it has moved. An extra cell says so
        // even if it is empty: in `A-1,1299,90,` the kopecks would become a barcode.
        let extra = json!({ "code": "extra_cells", "column": "", "detail": "more cells than there are columns" });
        let (mut cells, mut error) = (Vec::new(), (r.len() > columns.len()).then_some(extra));
        for (n, (cell, column)) in r.iter().zip(&columns).enumerate() {
            let Some(column) = &column.column else { continue };
            match column.read(&cell.replace('\0', "")) {
                Ok(Some(v)) => cells.push((n as u16, v.into_boxed_str())),
                Ok(None) => {}
                Err(e) => error = error.or(Some(explain(&e))),
            }
        }
        cells_in_all += cells.len();
        if cells_in_all > MAX_CELLS {
            return Err(AppError::invalid("too_many_rows", "file", "too many cells, divide the file"));
        }
        let cell =
            |at: Option<usize>| at.and_then(|at| cells.iter().find(|c| usize::from(c.0) == at)).map(|c| &*c.1).filter(|v| !v.is_empty());
        let sku = cell(sku_at).map(str::to_lowercase);
        if let Some(s) = &sku
            && !seen.insert(s.clone())
        {
            error = error.or(Some(json!({ "code": "sku_repeated", "column": "sku", "detail": "this SKU has already been in the file" })));
        }
        // Lines without anything in common are separate products. The first letter keeps a SKU from being taken
        // for a name of a product.
        let item = match (cell(product_at), sku) {
            (Some(p), _) => format!("p:{p}"),
            (None, Some(s)) => format!("s:{s}"),
            (None, None) => format!("l:{line}"),
        };
        lines.push(Line { line, item, cells, error });
    }
    if lines.is_empty() {
        return Err(bad("there is nothing under the header".into()));
    }
    if last_breaks > 0 && text.matches('"').count() % 2 == 1 {
        return Err(AppError::invalid("open_quote", "file", "a quote is not closed, so the rest of the file has become one cell"));
    }
    Ok(Sheet { columns, lines })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet(text: &[u8]) -> Result<Sheet> {
        read(text, &Languages { main: "uk".into(), all: vec!["uk".into(), "en".into()] }, "UAH")
    }

    fn cell(s: &Sheet, n: usize, c: Column) -> String {
        s.data(&s.lines[n]).get(&c).cloned().unwrap_or_else(|| "nothing".into())
    }
    fn name() -> Column {
        Column::Name("uk".into())
    }

    #[test]
    fn files_of_all_origins_are_read() {
        let s =
            sheet("\u{feff}Артикул;Назва;Ціна;Нотатки\nA-1;Футболка;1 200,50;x\n;;;\n\nA-2;\"Шапка\nзимова\";-;\nA-3;Шарф;5;\n".as_bytes())
                .unwrap();
        assert_eq!(s.columns.iter().map(|c| c.column.is_some()).collect::<Vec<_>>(), [true, true, true, false]);
        assert_eq!(s.lines.iter().map(|l| l.line).collect::<Vec<_>>(), [2, 5, 6], "as a spreadsheet numbers them");
        assert_eq!((cell(&s, 0, Column::Price("UAH".into())), cell(&s, 1, Column::Price("UAH".into()))), ("1200.5".into(), "".into()));
        let old_excel = encoding_rs::WINDOWS_1251.encode("Артикул;Назва\nA-1;Їжак").0.into_owned();
        assert_eq!(cell(&sheet(&old_excel).unwrap(), 0, name()), "Їжак");
        for (mark, bytes) in [([0xff, 0xfe], u16::to_le_bytes as fn(u16) -> [u8; 2]), ([0xfe, 0xff], u16::to_be_bytes)] {
            let utf16: Vec<u8> = mark.into_iter().chain("sku\tname\nA\tЇжак".encode_utf16().flat_map(bytes)).collect();
            assert_eq!(cell(&sheet(&utf16).unwrap(), 0, name()), "Їжак");
        }
    }

    #[test]
    fn one_damaged_letter_does_not_spoil_the_file() {
        let mut file = "sku,name,summary\nA,Чай зелений,добрий\nB,Чай чорний,міцни".as_bytes().to_vec();
        file.push(0xd0);
        let s = sheet(&file).unwrap();
        assert_eq!(cell(&s, 0, name()), "Чай зелений");
        assert!(s.lines[0].error.is_none() && s.lines[1].error.as_ref().unwrap()["code"] == "broken_text");
    }

    #[test]
    fn mistakes_are_shown_before_the_start() {
        let s = sheet("sku,price,status\nA,1 грн,active\nB,5,sold\na,5,active\nC,7,active\nD,1299,90,active\n".as_bytes()).unwrap();
        let codes: Vec<_> = s.lines.iter().map(|l| l.error.as_ref().map_or("", |e| e["code"].as_str().unwrap()).to_string()).collect();
        assert_eq!(codes, ["bad_number", "bad_value", "sku_repeated", "", "extra_cells"]);
        for line in ["L1,1299,90,200", "L1,1299,90,", "L1,1,2,"] {
            let s = sheet(format!("sku,price,weight_g\n{line}").as_bytes()).unwrap();
            assert_eq!(s.lines[0].error.as_ref().unwrap()["code"], "extra_cells", "{line}");
        }
        for (file, code) in [
            ("", "bad_table"),
            ("sku,name", "bad_table"),
            ("a,b\n1,2", "no_key_column"),
            ("sku,name,назва\n1,2,3", "same_column"),
            ("sku,name\n1,\"two\n3,four\n5,six", "open_quote"),
        ] {
            assert_eq!(sheet(file.as_bytes()).err().unwrap().code(), code, "{file:?}");
        }
        assert!(sheet(format!("sku{}\n1", ",x".repeat(600)).as_bytes()).is_err());
        assert_eq!(sheet("sku,name\n1,Монітор 27\"\n2,x".as_bytes()).unwrap().lines.len(), 2, "inches are not an open quote");
    }

    #[test]
    fn product_and_sku_are_not_mixed_up() {
        let s = sheet(b"product,sku\n77,A\n,77\n,").unwrap();
        assert_eq!(s.lines.iter().map(|l| l.item.as_str()).collect::<Vec<_>>(), ["p:77", "s:77"]);
    }
}
