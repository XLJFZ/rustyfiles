//! CSV / TSV as a table: the separator is detected (comma, semicolon — what Excel writes on a
//! Turkish system — or tab), quoted fields are parsed, the first row is the header. The first
//! 2 000 rows; the table scrolls both ways.

use gpui::*;
use rf_ui::FluentBuilder as _;

use crate::look::viewer::{Loaded, Prepared, Probe, Viewer};

const EXTENSIONS: &[&str] = &["csv", "tsv", "tab", "psv"];
const ROWS_MAX: usize = 2000;
const READ_MAX: u64 = 16 << 20;

#[derive(Default)]
pub struct CsvViewer {
    table: Option<std::rc::Rc<Table>>,
    error: Option<String>,
    loaded: Option<LoadedCsv>,
}

struct LoadedCsv {
    result: Result<Table, String>,
}

fn load_csv(path: &std::path::Path) -> LoadedCsv {
    LoadedCsv { result: load(path).map_err(|e| e.to_string()) }
}

struct Table {
    rows: Vec<Vec<String>>,
    /// Column widths in characters (capped).
    widths: Vec<usize>,
    /// Rows in the file beyond those shown.
    more: usize,
}

/// `text` without what stands in quotes: a comma in "Yılmaz, Ali" separates nothing, and a line break there ends no row.
fn outside_quotes(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut quoted = false;
    for c in text.chars() {
        // (as in `parse`, a quote opens only at the start of a field: 5" is five inches)
        if c == '"' && (quoted || out.chars().next_back().is_none_or(|b| matches!(b, '\n' | '\t' | ';' | ',' | '|'))) {
            quoted = !quoted;
        } else if !quoted {
            out.push(c);
        }
    }
    out
}

/// A first line `sep=;`, with which Excel is told the separator: it, and the text after that line.
fn told(text: &str) -> Option<(char, &str)> {
    let head = text.get(..4).filter(|h| h.eq_ignore_ascii_case("sep="))?;
    let mut rest = text[head.len()..].chars();
    let sep = rest.next().filter(|c| !matches!(c, '\r' | '\n' | '"'))?;
    let rest = rest.as_str();
    rest.strip_prefix("\r\n").or_else(|| rest.strip_prefix('\n')).map(|text| (sep, text))
}

/// The separator that splits the first lines most consistently.
pub(crate) fn detect(sample: &str) -> char {
    let sample = &outside_quotes(sample);
    let lines: Vec<&str> = sample.lines().take(20).filter(|l| !l.trim().is_empty()).collect();
    let mut best = (',', 0usize);
    for sep in ['\t', ';', ',', '|'] {
        let counts: Vec<usize> = lines.iter().map(|l| l.matches(sep).count()).collect();
        let first = counts.first().copied().unwrap_or(0);
        // the same count on every line scores; more columns wins ties
        if first > 0 && counts.iter().all(|&c| c == first) && first > best.1 {
            best = (sep, first);
        }
    }
    if best.1 > 0 {
        return best.0;
    }
    // ragged: the most frequent one
    ['\t', ';', ','].into_iter().max_by_key(|s| sample.matches(*s).count()).unwrap_or(',')
}

/// RFC 4180-style parsing: quotes, doubled quotes, separators and line breaks inside quotes.
pub(crate) fn parse(text: &str, sep: char, max_rows: usize) -> (Vec<Vec<String>>, usize) {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    let mut extra = 0usize;
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    field.push('"');
                    chars.next();
                }
                '"' => quoted = false,
                _ => field.push(c),
            }
            continue;
        }
        match c {
            '"' if field.is_empty() => quoted = true,
            c if c == sep => row.push(std::mem::take(&mut field)),
            '\r' => {}
            '\n' => {
                row.push(std::mem::take(&mut field));
                if rows.len() < max_rows {
                    rows.push(std::mem::take(&mut row));
                } else {
                    row.clear();
                    extra += 1;
                }
            }
            _ => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        if rows.len() < max_rows {
            rows.push(row);
        } else {
            extra += 1;
        }
    }
    (rows, extra)
}

fn load(path: &std::path::Path) -> std::io::Result<Table> {
    use std::io::Read;
    let mut buf = Vec::new();
    std::fs::File::open(path)?.take(READ_MAX).read_to_end(&mut buf)?;
    // UTF-8, UTF-16 or an old code page (Excel's plain "CSV"), as in the text viewer. The end of a long file can cut a letter in two,
    // and that is no sign of an old code page.
    if buf.len() as u64 == READ_MAX && let Err(e) = std::str::from_utf8(&buf) && e.error_len().is_none() {
        buf.truncate(e.valid_up_to());
    }
    let text = rf_core::textload::detect_and_decode(&buf).0;
    let text = text.trim_start_matches('\u{feff}');
    let told = told(text);
    let text = told.map_or(text, |(_, text)| text);
    let sep = if let Some((sep, _)) = told { sep } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("tsv")) { '\t' } else {
        // (64 KB, cut back to a character boundary: a multi-byte letter may straddle it)
        let mut cut = text.len().min(64 << 10);
        while !text.is_char_boundary(cut) {
            cut -= 1;
        }
        detect(&text[..cut])
    };
    let (rows, more) = parse(text, sep, ROWS_MAX);
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut widths = vec![3usize; cols];
    for r in rows.iter().take(500) {
        for (i, f) in r.iter().enumerate() {
            widths[i] = widths[i].max(f.chars().count().min(40));
        }
    }
    Ok(Table { rows, widths, more })
}

impl Viewer for CsvViewer {
    fn name(&self) -> &'static str {
        "csv"
    }
    fn priority(&self) -> i32 {
        -4
    }
    fn can_handle(&self, f: &Probe) -> bool {
        f.is_file() && EXTENSIONS.contains(&f.ext.as_str())
    }
    fn loader(&self) -> Option<fn(&Probe) -> Loaded> {
        Some(|f| Box::new(load_csv(&f.path)))
    }
    fn take_loaded(&mut self, loaded: Loaded) {
        self.loaded = loaded.downcast::<LoadedCsv>().ok().map(|l| *l);
    }
    fn prepare(&mut self, f: &Probe, _cx: &mut App) -> Prepared {
        self.table = None;
        self.error = None;
        let loaded = self.loaded.take().unwrap_or_else(|| load_csv(&f.path));
        match loaded.result {
            Ok(t) => self.table = Some(std::rc::Rc::new(t)),
            Err(e) => self.error = Some(e),
        }
        Prepared::new((1000.0, 700.0), super::file_name(&f.path))
    }
    fn render(&mut self, window: &mut Window, _cx: &mut App) -> AnyElement {
        let p = crate::theme::Palette::for_window(window);
        let Some(t) = &self.table else {
            return div().size_full().p_4().text_color(p.danger).child(self.error.clone().unwrap_or_default()).into_any_element();
        };
        let char_w = 8.6;
        let col_w: std::rc::Rc<Vec<f32>> = std::rc::Rc::new(t.widths.iter().map(|&w| w as f32 * char_w + 24.0).collect());
        let total: f32 = col_w.iter().sum::<f32>() + 48.0;
        // one row (only the rows on screen are built: the list below is virtual)
        let row = move |ri: usize, r: &[String], col_w: &[f32]| -> AnyElement {
            let header = ri == 0;
            let mut line = div()
                .flex()
                .flex_row()
                .h(px(26.))
                .items_center()
                .when(header, |d| d.bg(p.hover).font_weight(FontWeight::SEMIBOLD))
                .when(!header && ri % 2 == 0, |d| d.bg(p.tile_bg))
                .child(div().w(px(48.)).flex_shrink_0().px_2().text_right().text_color(p.text_tertiary).child(if header { String::new() } else { ri.to_string() }));
            for (ci, w) in col_w.iter().enumerate() {
                let v = r.get(ci).cloned().unwrap_or_default();
                line = line.child(
                    div()
                        .w(px(*w))
                        .flex_shrink_0()
                        .px_2()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .border_l_1()
                        .border_color(p.divider)
                        .child(v),
                );
            }
            line.into_any_element()
        };
        let header = t.rows.first().map(|r| row(0, r, &col_w));
        let body_rows = t.rows.len().saturating_sub(1);
        let n = body_rows + usize::from(t.more > 0);
        let (table, widths) = (t.clone(), col_w.clone());
        let list = uniform_list("dl-csv-rows", n, move |range, _window, _cx| {
            range
                .map(|i| {
                    if i < body_rows {
                        row(i + 1, &table.rows[i + 1], &widths)
                    } else {
                        div().h(px(26.)).px_3().flex().items_center().text_xs().text_color(p.text_secondary).child(format!("+{} {}", table.more, crate::t!("satır daha"))).into_any_element()
                    }
                })
                .collect()
        })
        .w(px(total))
        .flex_1()
        // a sideways wheel scrolls the table (the outer box), not the rows
        .map(|mut l| {
            l.style().restrict_scroll_to_axis = Some(true);
            l
        });
        // the header stays on top; the whole table scrolls sideways, the rows up and down
        div()
            .id("dl-csv")
            .size_full()
            .overflow_scroll()
            .bg(p.content_bg)
            .text_color(p.text)
            .text_sm()
            .font_family("Cascadia Mono")
            .child(div().flex().flex_col().w(px(total)).h_full().children(header).child(list))
            .into_any_element()
    }
    fn cleanup(&mut self) {
        self.table = None;
        self.error = None;
        self.loaded = None;
    }
}

#[cfg(test)]
mod tests {
    use super::{CsvViewer, Probe, ROWS_MAX, Viewer, detect, parse, told};

    fn probe(path: std::path::PathBuf) -> Probe {
        Probe { ext: Probe::ext_of(&path), path, head: Vec::new(), is_dir: false, exists: true }
    }

    #[test]
    fn separators_and_quotes() {
        assert_eq!(detect("ad;soyad;yaş\nAli;Veli;3\n"), ';');
        assert_eq!(detect("a,b,c\n1,2,3\n"), ',');
        assert_eq!(detect("a\tb\n1\t2\n"), '\t');
        // separators inside quotes do not count, also over a line break
        assert_eq!(detect("ad;not\n\"a, b, c, d\";1\n\"e,\nf, g\";2\n"), ';');
        assert_eq!(detect("boy,en\n5\",3\"\n6\",4\"\n"), ',');
        // the line for Excel names it and is no row
        assert_eq!(told("sep=;\r\na;b\r\n"), Some((';', "a;b\r\n")));
        assert_eq!(told("SEP=|\na|b"), Some(('|', "a|b")));
        assert_eq!((told("sep=\n;"), told("sep,a\n"), told("se")), (None, None, None));
        let (rows, more) = parse("ad,not\n\"Yılmaz, Ali\",\"satır\nkırık \"\"tırnak\"\"\"\nx,y\n", ',', 10);
        assert_eq!(more, 0);
        assert_eq!(rows[1], vec!["Yılmaz, Ali".to_string(), "satır\nkırık \"tırnak\"".to_string()]);
        assert_eq!(rows[2], vec!["x".to_string(), "y".to_string()]);
        let (rows, more) = parse("1\n2\n3\n4\n", ',', 2);
        assert_eq!((rows.len(), more), (2, 2));
    }

    #[test]
    fn loader_parses_csv_with_sep_quotes_and_row_limit_and_cleanup_clears_it() {
        let path = std::env::temp_dir().join(format!("rf-csv-load-{}.csv", std::process::id()));
        let mut raw = String::from("sep=;\r\nad;not\r\n\"Yılmaz; Ali\";\"satır\nkırık \"\"tırnak\"\"\"\r\n");
        for i in 0..(ROWS_MAX + 3) {
            raw.push_str(&format!("k{i};v{i}\r\n"));
        }
        std::fs::write(&path, raw.as_bytes()).expect("write temp csv");

        let mut viewer = CsvViewer::default();
        let loader = viewer.loader().expect("csv viewer has a loader");
        viewer.take_loaded(loader(&probe(path.clone())));
        let _ = std::fs::remove_file(&path);

        let table = viewer.loaded.as_ref().and_then(|l| l.result.as_ref().ok()).expect("csv loaded");
        assert_eq!(table.rows.len(), ROWS_MAX);
        assert_eq!(table.more, 5);
        assert_eq!(table.rows[0], vec!["ad".to_string(), "not".to_string()]);
        assert_eq!(table.rows[1], vec!["Yılmaz; Ali".to_string(), "satır\nkırık \"tırnak\"".to_string()]);
        assert_eq!(table.widths.len(), 2);

        viewer.cleanup();
        assert!(viewer.loaded.is_none());
    }

    /// Excel's plain "CSV" is in the user's old code page, and its Unicode text is UTF-16.
    #[test]
    fn letters_of_a_file_that_is_not_utf8_are_kept() {
        let text = "name;city\r\nMüller;Köln\r\nJosé;Málaga\r\nFrançois;Besançon\r\n";
        let old: Vec<u8> = text.chars().map(|c| u8::try_from(u32::from(c)).unwrap()).collect();
        let mut wide = vec![0xFF, 0xFE];
        wide.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        for (kind, raw) in [("old", old), ("utf16", wide), ("utf8", text.as_bytes().to_vec())] {
            let path = std::env::temp_dir().join(format!("rf-csv-{kind}-{}.csv", std::process::id()));
            std::fs::write(&path, raw).unwrap();
            let table = super::load(&path);
            let _ = std::fs::remove_file(&path);
            assert_eq!(table.unwrap().rows, [["name", "city"], ["Müller", "Köln"], ["José", "Málaga"], ["François", "Besançon"]], "{kind}");
        }
    }

    #[test]
    fn loader_reports_io_error_for_missing_file() {
        let missing = std::env::temp_dir().join(format!("rf-csv-missing-{}.csv", std::process::id()));
        let mut viewer = CsvViewer::default();
        let loader = viewer.loader().expect("csv viewer has a loader");
        viewer.take_loaded(loader(&probe(missing)));

        assert!(matches!(viewer.loaded.as_ref().map(|l| &l.result), Some(Err(_))));
        viewer.cleanup();
        assert!(viewer.loaded.is_none());
    }
}
