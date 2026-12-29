//! Documents read into something the previewer can draw without the program that made them:
//! Word, Excel and PowerPoint files (docx, xlsx, pptx), OpenDocument text, RTF and HTML become
//! Markdown or cleaned HTML; SQLite databases, crash dumps and prefetch files (see [`binary`])
//! become a Markdown summary. Text and structure only: no fonts, pictures or
//! page layout. Pure parsing, off the UI thread.

pub mod binary;
mod kindle;

use std::io::Read;
use std::path::Path;

use anyhow::{Context, Result, bail};

/// What a file was turned into.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Doc {
    Markdown(String),
    Html(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Docx,
    Xlsx,
    Pptx,
    /// EPUB book chapters as Markdown text.
    Epub,
    Kindle,
    /// OpenDocument text, spreadsheet or presentation (their text).
    Odf,
    /// A UYAP document, the Turkish courts' own format (`udf`).
    Udf,
    Rtf,
    Html,
    Sqlite,
    Minidump,
    Prefetch,
}

/// Gives a label of a summary in the user's language (the labels are our Turkish texts).
pub type Tr<'a> = &'a dyn Fn(&'static str) -> String;

/// The kind of a file by its extension (lowercase, no dot) and first bytes; None for anything
/// else. Content decides where an extension says little (`.db`, `.dmp`).
pub fn kind_of(ext: &str, head: &[u8]) -> Option<Kind> {
    let zip = head.starts_with(b"PK\x03\x04");
    match ext {
        "docx" | "docm" | "dotx" | "dotm" if zip => Some(Kind::Docx),
        "xlsx" | "xlsm" | "xltx" | "xltm" if zip => Some(Kind::Xlsx),
        "pptx" | "pptm" | "ppsx" | "ppsm" | "potx" | "potm" if zip => Some(Kind::Pptx),
        "epub" if zip => Some(Kind::Epub),
        "mobi" | "azw" | "azw3" | "prc" if kindle::has_signature(head) => Some(Kind::Kindle),
        "odt" | "ods" | "odp" | "ott" | "ots" | "otp" if zip => Some(Kind::Odf),
        "udf" if zip => Some(Kind::Udf),
        "rtf" if head.starts_with(b"{\\rtf") => Some(Kind::Rtf),
        "html" | "htm" | "xhtml" | "mht" | "mhtml" => Some(Kind::Html),
        "pf" if head.starts_with(b"MAM") || head.get(4..8) == Some(b"SCCA") => Some(Kind::Prefetch),
        _ if head.starts_with(b"SQLite format 3\0") => Some(Kind::Sqlite),
        _ if head.starts_with(b"MDMP") => Some(Kind::Minidump),
        _ => None,
    }
}

/// Reads the file as its kind.
pub fn read(path: &Path, kind: Kind, tr: Tr) -> Result<Doc> {
    Ok(match kind {
        Kind::Docx => Doc::Markdown(docx(path)?),
        Kind::Xlsx => Doc::Markdown(xlsx(path)?),
        Kind::Pptx => Doc::Markdown(pptx(path)?),
        Kind::Epub => Doc::Markdown(epub(path)?),
        Kind::Kindle => {
            let (text, shortened) = kindle::read(std::fs::File::open(path)?)?;
            let mut html = clean_html(text);
            if shortened {
                html.push_str("<p>…</p>");
            }
            Doc::Html(html)
        }
        Kind::Odf => Doc::Markdown(odf(path)?),
        Kind::Udf => Doc::Markdown(udf(path)?),
        Kind::Rtf => Doc::Markdown(rtf(&read_limited(path, 16 << 20)?)),
        Kind::Html => Doc::Html(html(&read_limited(path, 4 << 20)?)),
        Kind::Sqlite => Doc::Markdown(binary::sqlite(path, tr)?),
        Kind::Minidump => Doc::Markdown(binary::minidump(path, tr)?),
        Kind::Prefetch => Doc::Markdown(binary::prefetch(path, tr)?),
    })
}

/// The most text a preview carries (a longer document ends with a note saying so).
const OUT_MAX: usize = 1 << 20;

fn read_limited(path: &Path, max: u64) -> Result<Vec<u8>> {
    let mut buf = Vec::new();
    std::fs::File::open(path)?.take(max).read_to_end(&mut buf)?;
    Ok(buf)
}

/// Reads an EPUB through the converter's spine-aware parser and keeps its Markdown text.
fn epub(path: &Path) -> Result<String> {
    let mut notes = Vec::new();
    let doc = rf_convert::read_document(path)?;
    Ok(String::from_utf8(rf_convert::write_document(&doc, rf_convert::DocFormat::Md, &mut notes)?)?)
}

/// One member of a zip container as text (UTF-8, as OOXML and ODF parts are); None if absent.
fn zip_text(zip: &mut zip::ZipArchive<std::fs::File>, name: &str) -> Option<String> {
    let mut f = zip.by_name(name).ok()?;
    if f.size() > 64 << 20 {
        return None;
    }
    let mut s = String::new();
    f.read_to_string(&mut s).ok()?;
    Some(s)
}

fn open_zip(path: &Path) -> Result<zip::ZipArchive<std::fs::File>> {
    zip::ZipArchive::new(std::fs::File::open(path)?).context(crate::tr::tr("Belge açılamadı (zip değil)"))
}

// ---------------------------------------------------------------- Markdown writing

/// Escapes what Markdown would read as markup.
pub(crate) fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        if matches!(c, '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '|' | '#' | '~') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// A table cell: one line, no column separators.
pub(crate) fn cell(s: &str) -> String {
    esc(s.trim()).replace(['\r', '\n'], " ")
}

/// A paragraph being built from runs of text with their own bold / italic / struck-through.
#[derive(Default)]
struct Para {
    out: String,
    run: String,
    style: (bool, bool, bool),
}

impl Para {
    fn text(&mut self, t: &str, bold: bool, italic: bool) {
        self.styled(t, bold, italic, false);
    }

    /// [`Para::text`] for a run that can also be struck through (a UYAP document says so of its deleted words).
    fn styled(&mut self, t: &str, bold: bool, italic: bool, strike: bool) {
        if (bold, italic, strike) != self.style {
            self.flush();
            self.style = (bold, italic, strike);
        }
        self.run.push_str(t);
    }

    /// Ends the line, unless it has just begun.
    fn new_line(&mut self) {
        if self.run.chars().last().or(self.out.chars().last()).is_some_and(|c| c != '\n') {
            self.run.push('\n');
        }
    }

    /// Ends the run: its text goes out with the marks around the words (not around the spaces
    /// at its ends, which would stop them from being marks).
    fn flush(&mut self) {
        if self.run.is_empty() {
            return;
        }
        let run = std::mem::take(&mut self.run);
        let core = run.trim();
        if core.is_empty() {
            self.out.push_str(&run);
            return;
        }
        let lead = &run[..run.len() - run.trim_start().len()];
        let trail = &run[run.trim_end().len()..];
        let mark = match (self.style.0, self.style.1) {
            (true, true) => "***",
            (true, false) => "**",
            (false, true) => "*",
            _ => "",
        };
        let strike = if self.style.2 { "~~" } else { "" };
        self.out.push_str(lead);
        self.out.push_str(strike);
        self.out.push_str(mark);
        // a line break inside a paragraph is a hard break
        self.out.push_str(&esc(core).replace('\n', "  \n"));
        self.out.push_str(mark);
        self.out.push_str(strike);
        self.out.push_str(trail);
    }

    fn finish(mut self) -> String {
        self.flush();
        self.out
    }
}

/// Adds a block and a blank line; false once the preview is full.
fn push_block(out: &mut String, block: &str) -> bool {
    if out.len() > OUT_MAX {
        return false;
    }
    if !block.trim().is_empty() {
        out.push_str(block.trim_end_matches('\n'));
        out.push_str("\n\n");
    }
    true
}

fn end(mut out: String) -> String {
    if out.len() > OUT_MAX {
        out.push_str("\n\n*…*\n");
    }
    out
}

/// A Markdown table (the first row is its head); empty for no rows.
pub(crate) fn table(rows: &[Vec<String>]) -> String {
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    if cols == 0 {
        return String::new();
    }
    let mut out = String::new();
    for (i, r) in rows.iter().enumerate() {
        out.push('|');
        for c in 0..cols {
            out.push(' ');
            out.push_str(&r.get(c).map(|s| cell(s)).unwrap_or_default());
            out.push_str(" |");
        }
        out.push('\n');
        if i == 0 {
            out.push('|');
            out.push_str(&" --- |".repeat(cols));
            out.push('\n');
        }
    }
    out
}

// ---------------------------------------------------------------- docx

fn attr<'a>(n: roxmltree::Node<'a, '_>, name: &str) -> Option<&'a str> {
    n.attributes().find(|a| a.name() == name).map(|a| a.value())
}

fn child<'a, 'i>(n: roxmltree::Node<'a, 'i>, name: &str) -> Option<roxmltree::Node<'a, 'i>> {
    n.children().find(|c| c.tag_name().name() == name)
}

/// A run property that is on: present, and not switched off with val="0" / "false".
fn on(props: Option<roxmltree::Node>, name: &str) -> bool {
    props.and_then(|p| child(p, name)).is_some_and(|b| !matches!(attr(b, "val"), Some("0" | "false" | "none")))
}

/// Heading level of a paragraph style ("Heading2", Word's Turkish "Balk2", "Title").
fn heading_level(style: &str) -> Option<usize> {
    let s = style.to_ascii_lowercase();
    if s == "title" || s == "konubal" {
        return Some(1);
    }
    if s == "subtitle" || s == "altyaz" {
        return Some(2);
    }
    let digits = s.strip_prefix("heading").or_else(|| s.strip_prefix("balk"))?;
    digits.parse::<usize>().ok().filter(|n| (1..=6).contains(n))
}

/// Whether a node is a part of an equation: its letters are runs and texts too, but only the whole equation says what they mean.
fn in_equation(n: roxmltree::Node) -> bool {
    n.ancestors().skip(1).any(|a| a.tag_name().name() == "oMath")
}

/// The texts in an element of an Office file, in their order, an equation as one of them.
fn texts(n: roxmltree::Node) -> Vec<String> {
    let text = |d: roxmltree::Node| match d.tag_name().name() {
        "oMath" => Some(rf_convert::equation_text(d)),
        "t" if !in_equation(d) => d.text().map(str::to_string),
        _ => None,
    };
    n.descendants().filter_map(text).collect()
}

fn docx_para(p: roxmltree::Node) -> (String, Option<usize>, bool) {
    let props = child(p, "pPr");
    let level = props.and_then(|pp| child(pp, "pStyle")).and_then(|s| attr(s, "val")).and_then(heading_level);
    let listed = props.is_some_and(|pp| child(pp, "numPr").is_some());
    let mut para = Para::default();
    for r in p.descendants().filter(|n| matches!(n.tag_name().name(), "r" | "oMath") && !in_equation(*n)) {
        // (an equation in an `oMathPara` has a line of its own)
        let own_line = |n: Option<roxmltree::Node>| n.is_some_and(|n| n.tag_name().name() == "oMathPara");
        if own_line(r.parent()) || own_line(r.prev_sibling_element()) {
            para.new_line();
        }
        if r.tag_name().name() == "oMath" {
            para.text(&rf_convert::equation_text(r), false, false);
            continue;
        }
        let rp = child(r, "rPr");
        let (bold, italic) = (on(rp, "b"), on(rp, "i"));
        for c in r.children() {
            match c.tag_name().name() {
                "t" => para.text(c.text().unwrap_or(""), bold, italic),
                "tab" => para.text("\t", bold, italic),
                "br" | "cr" => para.text("\n", bold, italic),
                _ => {}
            }
        }
    }
    (para.finish(), level, listed)
}

fn docx_blocks(parent: roxmltree::Node, out: &mut String) -> bool {
    for n in parent.children() {
        let ok = match n.tag_name().name() {
            "p" => {
                let (text, level, listed) = docx_para(n);
                match (level, listed) {
                    // (a heading carries no marks of its own)
                    (Some(l), _) => push_block(out, &format!("{} {}", "#".repeat(l), text.replace("**", "").trim())),
                    (None, true) => push_block(out, &format!("- {}", text.trim())),
                    _ => push_block(out, &text),
                }
            }
            "tbl" => {
                let rows: Vec<Vec<String>> = n
                    .children()
                    .filter(|r| r.tag_name().name() == "tr")
                    .map(|r| {
                        r.children()
                            .filter(|c| c.tag_name().name() == "tc")
                            .map(|c| texts(c).join(" "))
                            .collect()
                    })
                    .collect();
                push_block(out, &table(&rows))
            }
            // content controls and the like wrap ordinary blocks
            "sdt" | "sdtContent" | "customXml" | "smartTag" => docx_blocks(n, out),
            _ => true,
        };
        if !ok {
            return false;
        }
    }
    true
}

fn docx(path: &Path) -> Result<String> {
    let mut zip = open_zip(path)?;
    let xml = zip_text(&mut zip, "word/document.xml").context(crate::tr::tr("Belgede metin bulunamadı"))?;
    let doc = roxmltree::Document::parse(&xml).context(crate::tr::tr("Belge okunamadı"))?;
    let Some(body) = doc.descendants().find(|n| n.tag_name().name() == "body") else { bail!(crate::tr::tr("Belgede metin bulunamadı")) };
    let mut out = String::new();
    docx_blocks(body, &mut out);
    Ok(end(out))
}

// ---------------------------------------------------------------- udf (UYAP)

/// A UYAP document (`.udf`: what the editor of Turkey's courts writes, a lawyer's petition or a court's paper). A zip whose
/// `content.xml` holds the whole text once, in one block, and then the document's shape as elements that point into that text by
/// offset and length, counted in UTF-16 units (the editor is a Java program): paragraphs of runs with their own bold, italic and
/// struck-through, tabs, lists, tables, page breaks, a header and a footer (shown once each, where the file has them). `comments.xml`, when there is one, holds the notes
/// written beside the text in the same shape, and `sign.sgn` a signature.
///
/// WHY (an email from a law office, 2026-12-17: "we lawyers mostly work with .udf files"). No specification is published; this
/// is written from two sample files that office sent, so an element they do not hold is passed over, never guessed at. Text and
/// structure only, as for the other documents here: no fonts, alignment, pictures or page layout.
fn udf(path: &Path) -> Result<String> {
    let mut zip = open_zip(path)?;
    let xml = zip_text(&mut zip, "content.xml").context(crate::tr::tr("Belgede metin bulunamadı"))?;
    let mut out = udf_content(&xml)?;
    if let Some(notes) = zip_text(&mut zip, "comments.xml").map(|x| udf_notes(&x)).filter(|n| !n.is_empty()) {
        push_block(&mut out, &format!("### {}", crate::tr::tr("Notlar")));
        for note in notes {
            push_block(&mut out, &note);
        }
    }
    // (said, not checked: checking a signature needs the courts' certificates, and a preview must not pass for a verdict)
    if zip.by_name("sign.sgn").is_ok() {
        push_block(&mut out, &format!("*{}*", crate::tr::tr("Belgede bir imza var (doğrulanmadı)")));
    }
    Ok(end(out))
}

/// The text a UYAP element points at: `startOffset` and `length` in UTF-16 units of the document's one text.
fn udf_slice(n: roxmltree::Node, units: &[u16]) -> String {
    let at = |name: &str| attr(n, name).and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
    let start = at("startOffset").min(units.len());
    let end = start.saturating_add(at("length")).min(units.len());
    String::from_utf16_lossy(&units[start..end])
}

/// The `template`'s own text as UTF-16 units, and its `elements`.
fn udf_parts<'a, 'i>(doc: &'a roxmltree::Document<'i>) -> Option<(Vec<u16>, roxmltree::Node<'a, 'i>)> {
    let template = doc.root_element();
    let text: String = child(template, "content")?.children().filter_map(|t| t.text()).collect();
    Some((text.encode_utf16().collect(), child(template, "elements")?))
}

/// One paragraph as Markdown, without what its list would put before it.
fn udf_para(p: roxmltree::Node, units: &[u16]) -> String {
    let mut para = Para::default();
    for c in p.children().filter(|c| c.is_element()) {
        let flag = |name: &str| attr(c, name) == Some("true");
        match c.tag_name().name() {
            // (the paragraph's own end is a run of its own, a line feed; the editor also leaves zero-width spaces where a table
            // or a break stands: neither is text)
            "content" => {
                let text = udf_slice(c, units).replace(['\n', '\r', '\u{200b}'], "");
                para.styled(&text, flag("bold"), flag("italic"), flag("strikethrough"));
            }
            "tab" => para.styled("\t", false, false, false),
            _ => {}
        }
    }
    para.finish()
}

/// Where the numbered lists of a UYAP document stand: the editor numbers a list by its `ListId`, and goes on counting after a
/// plain paragraph between two items (a petition's "1.", its explanation, then "2."), where Markdown would start again at 1.
#[derive(Default)]
struct UdfLists {
    /// The last number given, by list and level.
    counts: std::collections::HashMap<(String, usize), usize>,
    /// The level of the list item just written; 0 after anything else.
    last_level: usize,
}

impl UdfLists {
    /// The next number of this list at this level; the levels below it start again.
    fn next(&mut self, list: &str, level: usize) -> usize {
        self.counts.retain(|(id, l), _| id != list || *l <= level);
        let n = self.counts.entry((list.to_string(), level)).or_insert(0);
        *n += 1;
        *n
    }
}

fn udf_blocks(parent: roxmltree::Node, units: &[u16], lists: &mut UdfLists, out: &mut String) -> bool {
    for n in parent.children().filter(|n| n.is_element()) {
        let ok = match n.tag_name().name() {
            "paragraph" => {
                let text = udf_para(n, units);
                let text = text.trim();
                let (numbered, bulleted) = (attr(n, "Numbered") == Some("true"), attr(n, "Bulleted") == Some("true"));
                // a list item stands as deep as its level, but never more than one below the item before it: a deeper line
                // with nothing above it would be read as a code block
                let asked = attr(n, "ListLevel").and_then(|v| v.parse::<usize>().ok()).unwrap_or(1).clamp(1, 6);
                let level = asked.min(lists.last_level + 1);
                let indent = "   ".repeat(level - 1);
                if text.is_empty() {
                    true
                } else if numbered {
                    // (its own number, so that a list goes on after a paragraph; the editor's letters and Roman numerals
                    // become numbers here: Markdown has no other)
                    let number = lists.next(attr(n, "ListId").unwrap_or(""), asked);
                    lists.last_level = level;
                    push_block(out, &format!("{indent}{number}. {text}"))
                } else if bulleted {
                    lists.last_level = level;
                    push_block(out, &format!("{indent}- {text}"))
                } else {
                    lists.last_level = 0;
                    push_block(out, text)
                }
            }
            "table" => {
                lists.last_level = 0;
                let rows: Vec<Vec<String>> = n
                    .children()
                    .filter(|r| r.tag_name().name() == "row")
                    .map(|r| {
                        r.children()
                            .filter(|c| c.tag_name().name() == "cell")
                            .map(|c| c.children().filter(|p| p.tag_name().name() == "paragraph").map(|p| udf_para(p, units)).collect::<Vec<_>>().join(" "))
                            .collect()
                    })
                    .collect();
                // (the cells are Markdown already: `table` would escape their marks again)
                let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
                let mut t = String::new();
                for (i, r) in rows.iter().enumerate() {
                    t.push('|');
                    for c in 0..cols {
                        t.push(' ');
                        t.push_str(r.get(c).map(|s| s.trim().replace('|', "\\|")).unwrap_or_default().as_str());
                        t.push_str(" |");
                    }
                    t.push('\n');
                    if i == 0 {
                        t.push('|');
                        t.push_str(&" --- |".repeat(cols));
                        t.push('\n');
                    }
                }
                cols == 0 || push_block(out, &t)
            }
            // a new page: a rule, then what the break itself holds
            "page-break" => {
                lists.last_level = 0;
                push_block(out, "---") && udf_blocks(n, units, lists, out)
            }
            // what stands at the top and the bottom of the pages, once, where the file has it (first and last): a court's
            // paper often carries its file number only there
            "header" | "footer" => {
                lists.last_level = 0;
                udf_blocks(n, units, lists, out)
            }
            _ => true,
        };
        if !ok {
            return false;
        }
    }
    true
}

fn udf_content(xml: &str) -> Result<String> {
    let doc = roxmltree::Document::parse(xml).context(crate::tr::tr("Belge okunamadı"))?;
    let Some((units, elements)) = udf_parts(&doc) else { bail!(crate::tr::tr("Belgede metin bulunamadı")) };
    let mut out = String::new();
    udf_blocks(elements, &units, &mut UdfLists::default(), &mut out);
    Ok(out)
}

/// The notes of `comments.xml`, one line each: who wrote it, then the note. Empty when it cannot be read.
fn udf_notes(xml: &str) -> Vec<String> {
    let Ok(doc) = roxmltree::Document::parse(xml) else { return Vec::new() };
    let Some((units, elements)) = udf_parts(&doc) else { return Vec::new() };
    elements
        .children()
        .filter(|c| c.tag_name().name() == "comment")
        .filter_map(|c| {
            let text = c.children().filter(|p| p.tag_name().name() == "paragraph").map(|p| udf_para(p, &units)).collect::<Vec<_>>().join(" ");
            let text = text.trim();
            (!text.is_empty()).then(|| match attr(c, "usr").map(str::trim).filter(|u| !u.is_empty()) {
                Some(who) => format!("- **{}:** {text}", esc(who)),
                None => format!("- {text}"),
            })
        })
        .collect()
}

// ---------------------------------------------------------------- xlsx

/// "BC12" -> column 54 (0-based).
fn column_of(cell_ref: &str) -> usize {
    cell_ref.bytes().take_while(u8::is_ascii_alphabetic).fold(0usize, |n, b| n * 26 + (b.to_ascii_uppercase() - b'A') as usize + 1).saturating_sub(1)
}

const SHEET_ROWS: usize = 500;
const SHEET_COLS: usize = 40;

/// The number of a cell the way Excel shows it: 3.3 where the file says 3.3000000000000003, 350 for 350.0. A very long, very small or
/// very large one stays as the file has it.
fn shown_number(raw: &str) -> String {
    match raw.trim().parse::<f64>() {
        Ok(f) if f == 0.0 || (1e-9..1e15).contains(&f.abs()) => rf_convert::table::number_text(rf_convert::table::without_noise(f)),
        _ => raw.to_string(),
    }
}

fn xlsx_sheet(xml: &str, shared: &[String]) -> Result<(Vec<Vec<String>>, bool)> {
    let doc = roxmltree::Document::parse(xml).context(crate::tr::tr("Sayfa okunamadı"))?;
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut cut = false;
    for row in doc.descendants().filter(|n| n.tag_name().name() == "row") {
        if rows.len() >= SHEET_ROWS {
            cut = true;
            break;
        }
        let mut cells: Vec<String> = Vec::new();
        for c in row.children().filter(|n| n.tag_name().name() == "c") {
            let col = attr(c, "r").map_or(cells.len(), column_of);
            if col >= SHEET_COLS {
                cut = true;
                continue;
            }
            let raw = child(c, "v").and_then(|v| v.text()).unwrap_or("");
            let value = match attr(c, "t") {
                Some("s") => raw.parse::<usize>().ok().and_then(|i| shared.get(i)).cloned().unwrap_or_default(),
                Some("inlineStr") => c.descendants().filter(|t| t.tag_name().name() == "t").filter_map(|t| t.text()).collect(),
                Some("b") => if raw == "1" { "TRUE" } else { "FALSE" }.to_string(),
                None | Some("n") => shown_number(raw),
                _ => raw.to_string(),
            };
            if cells.len() <= col {
                cells.resize(col + 1, String::new());
            }
            cells[col] = value;
        }
        if cells.iter().any(|c| !c.is_empty()) {
            rows.push(cells);
        }
    }
    Ok((rows, cut))
}

/// The parts of a workbook or a presentation in the order it shows them, each with its name: `list` has one `item` for each, whose `r:id`
/// the relations beside it turn into a file. The files' own numbers are the order they were made in, with gaps where one was deleted.
fn office_parts(zip: &mut zip::ZipArchive<std::fs::File>, dir: &str, list: &str, item: &str) -> Option<Vec<(Option<String>, String)>> {
    let rels = zip_text(zip, &format!("{dir}/_rels/{list}.rels"))?;
    let rels = roxmltree::Document::parse(&rels).ok()?;
    let files: std::collections::HashMap<&str, &str> =
        rels.descendants().filter(|n| n.tag_name().name() == "Relationship").filter_map(|n| Some((attr(n, "Id")?, attr(n, "Target")?))).collect();
    let list = zip_text(zip, &format!("{dir}/{list}"))?;
    let list = roxmltree::Document::parse(&list).ok()?;
    let parts: Vec<_> = list
        .descendants()
        .filter(|n| n.tag_name().name() == item)
        .filter_map(|n| {
            // (the id of the relation has a namespace; a slide has a plain `id` too)
            let id = n.attributes().find(|a| a.name() == "id" && a.namespace().is_some())?.value();
            let target = *files.get(id)?;
            Some((attr(n, "name").map(str::to_string), target.strip_prefix('/').map_or_else(|| format!("{dir}/{target}"), str::to_string)))
        })
        .collect();
    (!parts.is_empty()).then_some(parts)
}

fn xlsx(path: &Path) -> Result<String> {
    let mut zip = open_zip(path)?;
    // the texts of the cells are kept once, apart from the sheets
    let shared: Vec<String> = match zip_text(&mut zip, "xl/sharedStrings.xml") {
        Some(xml) => {
            let doc = roxmltree::Document::parse(&xml).context(crate::tr::tr("Çalışma kitabı okunamadı"))?;
            doc.descendants()
                .filter(|n| n.tag_name().name() == "si")
                .map(|si| {
                    // (phonetic guides of East Asian text are not part of the cell's text)
                    si.descendants().filter(|t| t.tag_name().name() == "t" && !t.ancestors().any(|a| a.tag_name().name() == "rPh")).filter_map(|t| t.text()).collect()
                })
                .collect()
        }
        None => Vec::new(),
    };
    let sheets = office_parts(&mut zip, "xl", "workbook.xml", "sheet").unwrap_or_else(|| {
        let names: Vec<String> = zip_text(&mut zip, "xl/workbook.xml")
            .and_then(|xml| {
                let doc = roxmltree::Document::parse(&xml).ok()?;
                Some(doc.descendants().filter(|n| n.tag_name().name() == "sheet").filter_map(|s| attr(s, "name").map(str::to_string)).collect())
            })
            .unwrap_or_default();
        (1..=16usize).map(|i| (names.get(i - 1).cloned(), format!("xl/worksheets/sheet{i}.xml"))).collect()
    });
    let mut out = String::new();
    for (i, (name, part)) in sheets.into_iter().take(16).enumerate() {
        // (a chart on a sheet of its own has no cells)
        let Some(xml) = zip_text(&mut zip, &part).filter(|_| !part.contains("chartsheets/")) else { continue };
        let (rows, cut) = xlsx_sheet(&xml, &shared)?;
        let name = name.unwrap_or_else(|| format!("{}", i + 1));
        if !push_block(&mut out, &format!("## {}", esc(&name))) {
            break;
        }
        push_block(&mut out, &table(&rows));
        if cut {
            push_block(&mut out, "*…*");
        }
    }
    if out.is_empty() {
        bail!(crate::tr::tr("Çalışma kitabında sayfa bulunamadı"));
    }
    Ok(end(out))
}

// ---------------------------------------------------------------- pptx

fn pptx(path: &Path) -> Result<String> {
    let mut zip = open_zip(path)?;
    let mut out = String::new();
    let slides = office_parts(&mut zip, "ppt", "presentation.xml", "sldId").unwrap_or_else(|| {
        (1..=2000usize).map(|i| (None, format!("ppt/slides/slide{i}.xml"))).take_while(|(_, p)| zip.index_for_name(p).is_some()).collect()
    });
    // (the list is the file's own: one that names a slide a million times is read no longer than one without a list)
    for (i, (_, part)) in (1usize..).zip(slides.into_iter().take(2000)) {
        let Some(xml) = zip_text(&mut zip, &part) else { continue };
        let doc = roxmltree::Document::parse(&xml).context(crate::tr::tr("Slayt okunamadı"))?;
        let mut lines: Vec<String> = Vec::new();
        for p in doc.descendants().filter(|n| n.tag_name().name() == "p") {
            let text = texts(p).concat();
            if !text.trim().is_empty() {
                lines.push(text.trim().to_string());
            }
        }
        // the first text of a slide is, nearly always, its title
        let title = lines.first().cloned().unwrap_or_default();
        if !push_block(&mut out, &format!("## {i}. {}", esc(&title))) {
            break;
        }
        let rest: Vec<String> = lines.iter().skip(1).map(|l| format!("- {}", esc(l))).collect();
        push_block(&mut out, &rest.join("\n"));
    }
    if out.is_empty() {
        bail!(crate::tr::tr("Sunuda slayt bulunamadı"));
    }
    Ok(end(out))
}

// ---------------------------------------------------------------- OpenDocument

/// The text of a paragraph. Tabs, line breaks and spaces after one another are elements of their own; a footnote, a comment or a text
/// box inside it has paragraphs of its own, which come after this one. `depth`: how many elements further down are read (no document has
/// that many inside one another; a file made to have them would run out of the thread's stack here).
fn odf_text(n: roxmltree::Node, depth: usize, out: &mut String) {
    if depth == 0 {
        return;
    }
    for c in n.children() {
        match c.tag_name().name() {
            _ if c.is_text() => out.push_str(c.text().unwrap_or("")),
            "p" | "h" => {}
            "tab" => out.push('\t'),
            "line-break" => out.push('\n'),
            "s" => out.push_str(&" ".repeat(attr(c, "c").and_then(|v| v.parse::<usize>().ok()).unwrap_or(1).min(200))),
            // (who wrote a comment and when are not the paragraph's words)
            "annotation" => {}
            "note-citation" => {
                out.push('[');
                odf_text(c, depth - 1, out);
                out.push(']');
            }
            _ => odf_text(c, depth - 1, out),
        }
    }
}

fn odf(path: &Path) -> Result<String> {
    let mut zip = open_zip(path)?;
    let xml = zip_text(&mut zip, "content.xml").context(crate::tr::tr("Belgede metin bulunamadı"))?;
    let doc = roxmltree::Document::parse(&xml).context(crate::tr::tr("Belge okunamadı"))?;
    let mut out = String::new();
    for n in doc.descendants() {
        let name = n.tag_name().name();
        if name != "h" && name != "p" {
            continue;
        }
        // (a paragraph inside a paragraph-like parent is that parent's text already)
        // (text that was deleted while changes were tracked is kept in the file, before everything else)
        if n.ancestors().any(|a| a.tag_name().name() == "tracked-changes") {
            continue;
        }
        let mut text = String::new();
        odf_text(n, 64, &mut text);
        let block = if name == "h" {
            let level = attr(n, "outline-level").and_then(|l| l.parse::<usize>().ok()).unwrap_or(1).clamp(1, 6);
            format!("{} {}", "#".repeat(level), esc(text.trim()))
        } else {
            esc(text.trim()).replace('\n', "  \n")
        };
        if !push_block(&mut out, &block) {
            break;
        }
    }
    Ok(end(out))
}

// ---------------------------------------------------------------- RTF

/// Decodes one byte of an RTF `\'hh` escape with the document's code page.
fn ansi_char(byte: u8, codepage: u32) -> char {
    let label = format!("windows-{codepage}");
    let enc = encoding_rs::Encoding::for_label(label.as_bytes()).unwrap_or(encoding_rs::WINDOWS_1252);
    enc.decode_without_bom_handling(&[byte]).0.chars().next().unwrap_or('?')
}

/// The code pages in which a letter can take two bytes, and whether `byte` is the first of two.
fn double_byte(byte: u8, codepage: u32) -> Option<(&'static encoding_rs::Encoding, bool)> {
    let enc = match codepage {
        932 => encoding_rs::SHIFT_JIS,
        936 => encoding_rs::GBK,
        949 => encoding_rs::EUC_KR,
        950 => encoding_rs::BIG5,
        _ => return None,
    };
    // (0xA1 to 0xDF are the narrow kana of Japanese, one byte each)
    Some((enc, (0x81..=0xFE).contains(&byte) && !(codepage == 932 && (0xA0..=0xDF).contains(&byte))))
}

/// The code page of an RTF font's `\fcharsetN`. `None` where the document's own one stays: Western (0), the default (1), and the fonts
/// of symbols (2).
fn charset_codepage(charset: i32) -> Option<u32> {
    Some(match charset {
        128 => 932,
        129 => 949,
        134 => 936,
        136 => 950,
        161 => 1253,
        162 => 1254,
        163 => 1258,
        177 => 1255,
        178 => 1256,
        186 => 1257,
        204 => 1251,
        222 => 874,
        238 => 1250,
        _ => return None,
    })
}

/// Groups whose content is not the document's text.
const RTF_SKIP: &[&str] = &[
    "fonttbl", "colortbl", "stylesheet", "info", "pict", "object", "header", "footer", "headerl", "headerr", "footerl", "footerr", "footnote", "themedata", "colorschememapping",
    "latentstyles", "datastore", "listtable", "listoverridetable", "rsidtbl", "generator", "xmlnstbl", "mmathPr", "fldinst", "revtbl", "bkmkstart", "bkmkend",
];

/// RTF as Markdown: the text with its paragraphs, bold and italic. Tables come out as their
/// cells' text, one row a line.
fn rtf(bytes: &[u8]) -> String {
    #[derive(Clone, Copy)]
    struct State {
        bold: bool,
        italic: bool,
        skip: bool,
        /// How many characters follow a `\uN` for readers that don't know Unicode.
        uc: usize,
        /// The font in use, by its number in the font table; `None` is the document's own one.
        font: Option<i32>,
        /// The text is hidden, or was deleted while Word kept track of changes: Word shows neither on the page.
        hidden: bool,
        deleted: bool,
    }
    let mut stack: Vec<State> = Vec::new();
    let mut st = State { bold: false, italic: false, skip: false, uc: 1, font: None, hidden: false, deleted: false };
    let mut codepage = 1252u32;
    // the code pages of the fonts that name a script: WordPad writes the bytes of a Russian text in the one of its font, whatever the
    // document says at its start
    let mut fonts: std::collections::HashMap<i32, u32> = std::collections::HashMap::new();
    let mut default_font = 0;
    let mut out = String::new();
    let mut para = Para::default();
    let mut pending_skip = 0usize;
    // the first half of a letter that is not whole yet: a byte of a double-byte code page, or a \u that needs a second one
    let mut lead: Option<u8> = None;
    let mut high: Option<u32> = None;
    let mut i = 0;
    let n = bytes.len();
    macro_rules! put {
        ($s:expr) => {
            if !(st.skip || st.hidden || st.deleted) {
                if pending_skip > 0 {
                    pending_skip -= 1;
                } else {
                    para.text($s, st.bold, st.italic);
                }
            }
        };
    }
    macro_rules! byte {
        ($b:expr) => {{
            let b: u8 = $b;
            let mut buf = [0u8; 4];
            let codepage = fonts.get(&st.font.unwrap_or(default_font)).copied().unwrap_or(codepage);
            match double_byte(b, codepage) {
                _ if st.skip || st.hidden || st.deleted => {}
                _ if pending_skip > 0 => pending_skip -= 1,
                Some((enc, _)) if lead.is_some() => put!(&enc.decode_without_bom_handling(&[lead.take().unwrap_or(0), b]).0),
                Some((_, true)) => lead = Some(b),
                _ if b < 0x80 => put!((b as char).encode_utf8(&mut buf)),
                Some((enc, _)) => put!(&enc.decode_without_bom_handling(&[b]).0),
                None => put!(ansi_char(b, codepage).encode_utf8(&mut buf)),
            }
        }};
    }
    while i < n && out.len() <= OUT_MAX {
        match bytes[i] {
            b'{' => {
                stack.push(st);
                i += 1;
            }
            b'}' => {
                st = stack.pop().unwrap_or(st);
                i += 1;
            }
            b'\\' => {
                i += 1;
                if i >= n {
                    break;
                }
                let c = bytes[i];
                if c.is_ascii_alphabetic() {
                    let start = i;
                    while i < n && bytes[i].is_ascii_alphabetic() {
                        i += 1;
                    }
                    let word = std::str::from_utf8(&bytes[start..i]).unwrap_or("");
                    let num_start = i;
                    if i < n && (bytes[i] == b'-' || bytes[i].is_ascii_digit()) {
                        i += 1;
                        while i < n && bytes[i].is_ascii_digit() {
                            i += 1;
                        }
                    }
                    let num: Option<i32> = std::str::from_utf8(&bytes[num_start..i]).ok().and_then(|s| s.parse().ok());
                    // one space after a control word belongs to it
                    if i < n && bytes[i] == b' ' {
                        i += 1;
                    }
                    match word {
                        "par" | "sect" | "page" | "row" => {
                            if !st.skip {
                                let done = std::mem::take(&mut para).finish();
                                push_block(&mut out, &done);
                            }
                        }
                        // so many bytes of a picture follow as they are: a brace among them is not the end of a group
                        "bin" => i = i.saturating_add(num.unwrap_or(0).max(0) as usize).min(n),
                        "line" => put!("\n"),
                        "tab" | "cell" => put!("\t"),
                        "b" => st.bold = num != Some(0),
                        "i" => st.italic = num != Some(0),
                        "plain" => (st.bold, st.italic, st.font, st.hidden, st.deleted) = (false, false, None, false, false),
                        "v" => st.hidden = num != Some(0),
                        "deleted" => st.deleted = num != Some(0),
                        "deff" => default_font = num.unwrap_or(0),
                        // (in the font table too, where it says which font the rest is about)
                        "f" => st.font = num,
                        "fcharset" => {
                            if let (Some(font), Some(page)) = (st.font, num.and_then(charset_codepage)) {
                                fonts.insert(font, page);
                            }
                        }
                        "ansicpg" => codepage = num.unwrap_or(1252).max(0) as u32,
                        "uc" => st.uc = num.unwrap_or(1).max(0) as usize,
                        "u" => {
                            if let Some(v) = num {
                                // (negative: 16-bit values written signed)
                                let code = if v < 0 { (v + 65536) as u32 } else { v as u32 };
                                // (an emoji is written as two halves, one \u after the other)
                                let code = match (high.take(), code) {
                                    (_, 0xD800..=0xDBFF) => {
                                        high = Some(code);
                                        code
                                    }
                                    (Some(h), 0xDC00..=0xDFFF) => 0x10000 + ((h - 0xD800) << 10) + (code - 0xDC00),
                                    _ => code,
                                };
                                if let Some(ch) = char::from_u32(code) {
                                    let mut b = [0u8; 4];
                                    put!(ch.encode_utf8(&mut b));
                                }
                                if !(st.skip || st.hidden || st.deleted) {
                                    pending_skip = st.uc;
                                }
                            }
                        }
                        "emdash" => put!("—"),
                        "endash" => put!("–"),
                        "bullet" => put!("•"),
                        "emspace" => put!("\u{2003}"),
                        "enspace" => put!("\u{2002}"),
                        "qmspace" => put!("\u{2005}"),
                        "lquote" => put!("‘"),
                        "rquote" => put!("’"),
                        "ldblquote" => put!("“"),
                        "rdblquote" => put!("”"),
                        w if RTF_SKIP.contains(&w) => st.skip = true,
                        _ => {}
                    }
                } else {
                    i += 1;
                    match c {
                        b'\'' => {
                            let hex = bytes.get(i..i + 2).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
                            i = (i + 2).min(n);
                            if let Some(b) = hex {
                                byte!(b);
                            }
                        }
                        // "\*": a group newer readers know and older ones are told to ignore
                        b'*' => st.skip = true,
                        b'~' => put!("\u{a0}"),
                        // a hyphen at which the line must not break ("\-" is one that only shows at the end of a line)
                        b'_' => put!("-"),
                        b'\\' | b'{' | b'}' => {
                            let s = [c];
                            put!(std::str::from_utf8(&s).unwrap_or(""));
                        }
                        b'\r' | b'\n' => {
                            if !st.skip {
                                let done = std::mem::take(&mut para).finish();
                                push_block(&mut out, &done);
                            }
                        }
                        _ => {}
                    }
                }
            }
            b'\r' | b'\n' => i += 1,
            _ => {
                // plain text up to the next control character (ASCII in RTF; anything else as
                // the code page has it)
                let start = i;
                while i < n && !matches!(bytes[i], b'{' | b'}' | b'\\' | b'\r' | b'\n') {
                    i += 1;
                }
                if !st.skip {
                    for &b in &bytes[start..i] {
                        byte!(b);
                    }
                }
            }
        }
    }
    push_block(&mut out, &para.finish());
    end(out)
}

// ---------------------------------------------------------------- HTML

/// Cuts every `<tag ...>...</tag>` block out of `html` (case-insensitive).
fn strip_blocks(html: &str, tag: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let (open, close) = (format!("<{tag}"), format!("</{tag}"));
    let mut out = String::with_capacity(html.len());
    let mut at = 0;
    while let Some(i) = lower[at..].find(&open) {
        let start = at + i;
        // "<style" but not "<styles"
        let after = lower.as_bytes().get(start + open.len()).copied().unwrap_or(b'>');
        if after.is_ascii_alphanumeric() {
            out.push_str(&html[at..start + open.len()]);
            at = start + open.len();
            continue;
        }
        out.push_str(&html[at..start]);
        match lower[start..].find(&close) {
            Some(j) => {
                let end = start + j;
                at = lower[end..].find('>').map_or(html.len(), |k| end + k + 1);
            }
            None => {
                at = html.len();
            }
        }
    }
    out.push_str(&html[at..]);
    out
}

/// The page of a web page saved as one file (.mht), which is written like a mail with the page and its pictures as parts: its bytes, and
/// its encoding where the part names it. `None` for a file that is no such mail.
fn mail_part(bytes: &[u8], depth: usize) -> Option<(Vec<u8>, Option<String>)> {
    // the head goes to the first empty line; a line that begins with a space goes on with the one before
    let mut headers: Vec<String> = Vec::new();
    let mut at = 0;
    loop {
        let end = bytes[at..].iter().position(|&b| b == b'\n').map_or(bytes.len(), |i| at + i);
        let line = String::from_utf8_lossy(&bytes[at..end]);
        let line = line.trim_end();
        at = (end + 1).min(bytes.len());
        if line.is_empty() && !headers.is_empty() {
            break;
        } else if line.starts_with([' ', '\t']) && !headers.is_empty() {
            headers.last_mut()?.push_str(line);
        } else if line.split_once(':').is_some_and(|(k, _)| !k.is_empty() && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')) {
            headers.push(line.to_string());
        } else if !line.is_empty() || at == bytes.len() {
            return None;
        }
        if at == bytes.len() {
            return None;
        }
    }
    let header = |name: &str| headers.iter().find_map(|h| h.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.trim()));
    if depth == 0 {
        header("MIME-Version")?;
    }
    let kind = header("Content-Type")?;
    let param = |name: &str| {
        kind.split(';').skip(1).find_map(|p| p.split_once('=').filter(|(k, _)| k.trim().eq_ignore_ascii_case(name)).map(|(_, v)| v.trim().trim_matches('"').to_string()))
    };
    let body = &bytes[at..];
    let kind = kind.to_ascii_lowercase();
    if kind.starts_with("multipart/") && depth < 4 {
        let mark = format!("--{}", param("boundary")?);
        let starts: Vec<usize> = (0..body.len()).filter(|&i| (i == 0 || body[i - 1] == b'\n') && body[i..].starts_with(mark.as_bytes())).collect();
        return starts.iter().enumerate().find_map(|(n, &from)| {
            let from = body[from..].iter().position(|&b| b == b'\n').map(|i| from + i + 1)?;
            mail_part(body.get(from..starts.get(n + 1).copied().unwrap_or(body.len()))?, depth + 1)
        });
    }
    if !kind.starts_with("text/html") && !kind.starts_with("application/xhtml") {
        return None;
    }
    let page = match header("Content-Transfer-Encoding").unwrap_or_default().to_ascii_lowercase().as_str() {
        "quoted-printable" => quoted_printable(body),
        "base64" => base64(body),
        _ => body.to_vec(),
    };
    Some((page, param("charset")))
}

/// `=C3=BC` is a byte each, and a `=` at the end of a line only breaks the line.
fn quoted_printable(b: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |at: usize| b.get(at).and_then(|&c| (c as char).to_digit(16));
        if b[i] != b'=' {
            out.push(b[i]);
            i += 1;
        } else if let (Some(h), Some(l)) = (hex(i + 1), hex(i + 2)) {
            out.push((h * 16 + l) as u8);
            i += 3;
        } else if b[i + 1..].starts_with(b"\r\n") {
            i += 3;
        } else if b[i + 1..].starts_with(b"\n") {
            i += 2;
        } else {
            out.push(b'=');
            i += 1;
        }
    }
    out
}

fn base64(b: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(b.len() / 4 * 3);
    let (mut bits, mut n) = (0u32, 0);
    for &c in b {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        bits = bits << 6 | u32::from(v);
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
        }
    }
    out
}

/// The page as text in its own encoding (a byte order mark, else the `charset` it names, else
/// UTF-8), without scripts and style sheets: what is left is drawn as a document.
fn html(bytes: &[u8]) -> String {
    if let Some((page, charset)) = mail_part(bytes, 0) {
        let enc = charset.and_then(|c| encoding_rs::Encoding::for_label(c.as_bytes()));
        return enc.map_or_else(|| html(&page), |e| clean_html(e.decode(&page).0.into_owned()));
    }
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]).to_ascii_lowercase();
    let named = head.find("charset=").map(|i| {
        let rest = head[i + 8..].trim_start_matches(['"', '\'', ' ']);
        rest.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_')).next().unwrap_or("").to_string()
    });
    let enc = encoding_rs::Encoding::for_bom(bytes)
        .map(|(e, _)| e)
        .or_else(|| named.and_then(|l| encoding_rs::Encoding::for_label(l.as_bytes())));
    // (a page that does not say it is read as the text viewer reads a text: UTF-8 where it is that, else its old code page)
    let Some(enc) = enc else { return clean_html(rf_core::textload::detect_and_decode(bytes).0) };
    clean_html(enc.decode(bytes).0.into_owned())
}

fn clean_html(mut out: String) -> String {
    for tag in ["script", "style", "noscript", "template", "svg", "head"] {
        out = strip_blocks(&out, tag);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn zip_of(path: &Path, files: &[(&str, &str)]) {
        let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        for (name, text) in files {
            z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(text.as_bytes()).unwrap();
        }
        z.finish().unwrap();
    }

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("rf-docs-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d.join(name)
    }

    #[test]
    fn templates_and_shows_with_macros_are_documents_too() {
        for (ext, kind) in [("dotm", Kind::Docx), ("xltm", Kind::Xlsx), ("ppsm", Kind::Pptx), ("potm", Kind::Pptx), ("ots", Kind::Odf), ("otp", Kind::Odf)] {
            assert_eq!(kind_of(ext, b"PK\x03\x04"), Some(kind), "{ext}");
            assert_eq!(kind_of(ext, b"not a zip"), None, "{ext}");
        }
    }

    #[test]
    fn word_document_becomes_markdown() {
        let p = tmp("a.docx");
        let xml = r#"<?xml version="1.0"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>
<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Rapor</w:t></w:r></w:p>
<w:p><w:r><w:t xml:space="preserve">Bu </w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>önemli</w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t xml:space="preserve"> bir </w:t></w:r><w:r><w:rPr><w:i/></w:rPr><w:t>not</w:t></w:r><w:r><w:t>: 2*3</w:t></w:r></w:p>
<w:p><w:pPr><w:numPr><w:ilvl w:val="0"/></w:numPr></w:pPr><w:r><w:t>madde</w:t></w:r></w:p>
<w:tbl><w:tr><w:tc><w:p><w:r><w:t>Ad</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>Tutar</w:t></w:r></w:p></w:tc></w:tr>
<w:tr><w:tc><w:p><w:r><w:t>a|b</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>5</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
</w:body></w:document>"#;
        zip_of(&p, &[("word/document.xml", xml)]);
        assert_eq!(kind_of("docx", b"PK\x03\x04"), Some(Kind::Docx));
        let Doc::Markdown(md) = read(&p, Kind::Docx, &|s| s.to_string()).unwrap() else { panic!() };
        assert!(md.starts_with("# Rapor\n\n"), "{md}");
        // adjacent bold runs are one; the spaces stay outside the marks; "*" is escaped
        assert!(md.contains("Bu **önemli bir** *not*: 2\\*3\n\n"), "{md}");
        assert!(md.contains("- madde\n\n"), "{md}");
        assert!(md.contains("| Ad | Tutar |\n| --- | --- |\n| a\\|b | 5 |\n"), "{md}");
    }

    #[test]
    fn an_equation_is_not_shown_as_its_bare_letters() {
        let arg = |name: &str, t: &str| format!("<m:{name}><m:r><m:t>{t}</m:t></m:r></m:{name}>");
        let half = format!("<m:oMath><m:f>{}{}</m:f></m:oMath>", arg("num", "x+1"), arg("den", "2"));
        let run = |t: &str| format!("<w:r><w:t xml:space=\"preserve\">{t}</w:t></w:r>");
        let xml = format!(
            r#"<w:document xmlns:w="w" xmlns:m="m"><w:body><w:p>{}{half}{}</w:p><w:p><m:oMathPara>{half}{half}</m:oMathPara></w:p><w:p>{}<m:oMathPara>{half}</m:oMathPara>{}</w:p><w:tbl><w:tr><w:tc><w:p>{}{half}</w:p></w:tc></w:tr></w:tbl></w:body></w:document>"#,
            run("y = "),
            run(" here"),
            run("over"),
            run("under"),
            run("y =")
        );
        let p = tmp("equation.docx");
        zip_of(&p, &[("word/document.xml", &xml)]);
        let Doc::Markdown(md) = read(&p, Kind::Docx, &|s| s.to_string()).unwrap() else { panic!() };
        assert_eq!(md, "y = (x+1)/2 here\n\n(x+1)/2  \n(x+1)/2\n\nover  \n(x+1)/2  \nunder\n\n| y = (x+1)/2 |\n| --- |\n\n");
        let p = tmp("equation.pptx");
        let slide = format!(r#"<p:sld xmlns:p="p" xmlns:a="a" xmlns:a14="a14" xmlns:m="m"><a:p><a:r><a:t>Half</a:t></a:r></a:p><a:p><a:r><a:t>y = </a:t></a:r><a14:m>{half}</a14:m></a:p></p:sld>"#);
        zip_of(&p, &[("ppt/slides/slide1.xml", &slide)]);
        let Doc::Markdown(md) = read(&p, Kind::Pptx, &|s| s.to_string()).unwrap() else { panic!() };
        assert_eq!(md, "## 1. Half\n\n- y = (x+1)/2\n\n");
    }

    #[test]
    fn a_saved_web_page_shows_the_page_and_not_the_mail_around_it() {
        // as Edge and Chrome save it
        let mht = "From: <Saved by Blink>\r\nSubject: =?utf-8?Q?x?=\r\nMIME-Version: 1.0\r\nContent-Type: multipart/related;\r\n\ttype=\"text/html\";\r\n\tboundary=\"----B1\"\r\n\r\n\r\n------B1\r\nContent-Type: text/html\r\nContent-Transfer-Encoding: quoted-printable\r\nContent-Location: https://x/\r\n\r\n<html><head><meta charset=3D\"utf-8\"><title>T</title></head><body><p>G=C3=BCn=\r\nayd=C4=B1n 1=3D1</p></body></html>\r\n------B1\r\nContent-Type: image/png\r\nContent-Transfer-Encoding: base64\r\n\r\niVBORw0KGgo=\r\n------B1--\r\n";
        let out = html(mht.as_bytes());
        assert_eq!(out.split_whitespace().collect::<Vec<_>>().join(" "), "<html><body><p>Günaydın 1=1</p></body></html>");
        // as Word saves it: the encoding is only in the part's head, and here the page is in base64
        let word = b"MIME-Version: 1.0\nContent-Type: multipart/related; boundary=\"=_X\"\n\nThis document is a Single File Web Page.\n\n--=_X\nContent-Location: file:///C:/a.htm\nContent-Transfer-Encoding: base64\nContent-Type: text/html; charset=\"windows-1254\"\n\nPHA+3f48\nL3A+\n\n--=_X--\n";
        assert_eq!(html(word), "<p>İş</p>");
        // a page that is no mail stays as it is
        assert_eq!(html(b"<p>Content-Type: text/html</p>"), "<p>Content-Type: text/html</p>");
        assert_eq!(html(b"MIME-Version: 1.0\n\nno page"), "MIME-Version: 1.0\n\nno page");
    }

    #[test]
    fn epub_is_a_document() {
        assert_eq!(kind_of("epub", b"PK\x03\x04"), Some(Kind::Epub));
        assert_eq!(kind_of("epub", b"not a zip"), None);
    }

    #[test]
    fn a_sheet_shows_its_numbers_without_the_noise_of_the_file() {
        for (raw, shown) in [
            ("3.3000000000000003", "3.3"),
            ("350.0", "350"),
            ("-0.30000000000000004", "-0.3"),
            ("0", "0"),
            ("3.141592653589793", "3.141592653589793"),
            ("12345678901234567", "12345678901234567"),
            ("1E-300", "1E-300"),
            ("NaN", "NaN"),
            ("", ""),
        ] {
            assert_eq!(super::shown_number(raw), shown, "{raw}");
        }
        // (a text that looks like a number keeps every digit)
        let xml = r#"<worksheet xmlns="x"><sheetData><row r="1"><c r="A1"><v>2.5000000000000004</v></c><c r="B1" t="str"><v>1.50</v></c></row></sheetData></worksheet>"#;
        assert_eq!(super::xlsx_sheet(xml, &[]).unwrap().0, [["2.5", "1.50"]]);
    }

    #[test]
    fn sheets_and_slides_are_in_the_order_they_are_shown() {
        let rels = |list: &[(&str, &str)]| {
            let all: String = list.iter().map(|(id, to)| format!(r#"<Relationship Id="{id}" Type="t" Target="{to}"/>"#)).collect();
            format!(r#"<Relationships xmlns="rel">{all}</Relationships>"#)
        };
        // the first sheet was deleted, the last one was moved to the front, and one is only a chart
        let p = tmp("order.xlsx");
        let sheet = |v: &str| format!(r#"<worksheet xmlns="x"><sheetData><row r="1"><c r="A1"><v>{v}</v></c></row></sheetData></worksheet>"#);
        zip_of(
            &p,
            &[
                ("xl/workbook.xml", r#"<workbook xmlns="x" xmlns:r="r"><sheets><sheet name="Mart" sheetId="3" r:id="rId3"/><sheet name="Grafik" sheetId="4" r:id="rId4"/><sheet name="Subat" sheetId="2" r:id="rId2"/></sheets></workbook>"#),
                ("xl/_rels/workbook.xml.rels", &rels(&[("rId2", "worksheets/sheet2.xml"), ("rId3", "/xl/worksheets/sheet3.xml"), ("rId4", "chartsheets/sheet1.xml")])),
                ("xl/worksheets/sheet2.xml", &sheet("22")),
                ("xl/worksheets/sheet3.xml", &sheet("33")),
                ("xl/chartsheets/sheet1.xml", "<chartsheet/>"),
            ],
        );
        let Doc::Markdown(md) = read(&p, Kind::Xlsx, &|s| s.to_string()).unwrap() else { panic!() };
        assert_eq!(md, "## Mart\n\n| 33 |\n| --- |\n\n## Subat\n\n| 22 |\n| --- |\n\n");

        let p = tmp("order.pptx");
        let slide = |t: &str| format!(r#"<p:sld xmlns:p="p" xmlns:a="a"><a:p><a:r><a:t>{t}</a:t></a:r></a:p></p:sld>"#);
        zip_of(
            &p,
            &[
                ("ppt/presentation.xml", r#"<p:presentation xmlns:p="p" xmlns:r="r"><p:sldIdLst><p:sldId id="258" r:id="rId9"/><p:sldId id="256" r:id="rId7"/></p:sldIdLst></p:presentation>"#),
                ("ppt/_rels/presentation.xml.rels", &rels(&[("rId7", "slides/slide2.xml"), ("rId9", "slides/slide4.xml")])),
                ("ppt/slides/slide2.xml", &slide("iki")),
                ("ppt/slides/slide4.xml", &slide("dort")),
            ],
        );
        let Doc::Markdown(md) = read(&p, Kind::Pptx, &|s| s.to_string()).unwrap() else { panic!() };
        assert_eq!(md, "## 1. dort\n\n## 2. iki\n\n");
    }

    #[test]
    fn workbook_and_slides_become_markdown() {
        let p = tmp("a.xlsx");
        zip_of(
            &p,
            &[
                ("xl/sharedStrings.xml", r#"<sst xmlns="x"><si><t>Ürün</t></si><si><r><t>Fi</t></r><r><t>yat</t></r></si><si><t>Elma</t></si></sst>"#),
                ("xl/workbook.xml", r#"<workbook xmlns="x"><sheets><sheet name="Satış" sheetId="1"/></sheets></workbook>"#),
                (
                    "xl/worksheets/sheet1.xml",
                    r#"<worksheet xmlns="x"><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c></row><row r="2"><c r="A2" t="s"><v>2</v></c><c r="C2"><v>12.5</v></c></row></sheetData></worksheet>"#,
                ),
            ],
        );
        let Doc::Markdown(md) = read(&p, Kind::Xlsx, &|s| s.to_string()).unwrap() else { panic!() };
        // (C2 with B2 empty: the cell stays in its column)
        assert_eq!(md, "## Satış\n\n| Ürün | Fiyat |  |\n| --- | --- | --- |\n| Elma |  | 12.5 |\n\n");
        assert_eq!(column_of("A1"), 0);
        assert_eq!(column_of("AB7"), 27);

        let p = tmp("a.pptx");
        let slide = |t: &str, b: &str| format!(r#"<p:sld xmlns:p="p" xmlns:a="a"><p:sp><p:txBody><a:p><a:r><a:t>{t}</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:txBody><a:p><a:r><a:t>{b}</a:t></a:r></a:p><a:p/></p:txBody></p:sp></p:sld>"#);
        zip_of(&p, &[("ppt/slides/slide1.xml", &slide("Giriş", "ilk madde")), ("ppt/slides/slide2.xml", &slide("Sonuç", "son"))]);
        let Doc::Markdown(md) = read(&p, Kind::Pptx, &|s| s.to_string()).unwrap() else { panic!() };
        assert_eq!(md, "## 1. Giriş\n\n- ilk madde\n\n## 2. Sonuç\n\n- son\n\n");
    }

    #[test]
    fn an_opendocument_text_keeps_its_tabs_breaks_and_notes_apart() {
        let p = tmp("a.odt");
        let xml = r#"<o:document-content xmlns:o="o" xmlns:t="t" xmlns:d="d" xmlns:dc="dc"><o:body><o:text>
<t:tracked-changes><t:changed-region><t:deletion><t:p>silinen</t:p></t:deletion></t:changed-region></t:tracked-changes>
<t:h t:outline-level="2">Bir<t:s/>başlık</t:h>
<t:p>Ad<t:tab/>Soyad<t:line-break/><t:span>ikinci<t:s t:c="3"/>satır</t:span><t:note><t:note-citation>1</t:note-citation><t:note-body><t:p>dipnot</t:p></t:note-body></t:note><o:annotation><dc:creator>Can</dc:creator><t:p>yorum</t:p></o:annotation>.</t:p>
</o:text></o:body></o:document-content>"#;
        zip_of(&p, &[("content.xml", xml)]);
        let Doc::Markdown(md) = read(&p, Kind::Odf, &|s| s.to_string()).unwrap() else { panic!() };
        assert_eq!(md, "## Bir başlık\n\nAd\tSoyad  \nikinci   satır\\[1\\].\n\ndipnot\n\nyorum\n\n");
    }

    /// A file can be made to put any number of elements inside one another; reading it must not run out of stack.
    #[test]
    fn an_opendocument_text_nested_without_end_is_read_only_so_deep() {
        let deep = |n: usize| format!(r#"<t:p xmlns:t="t">önce{}sonra{}</t:p>"#, "<t:span>".repeat(n), "</t:span>".repeat(n));
        let text = |n: usize| {
            let xml = deep(n);
            let mut out = String::new();
            odf_text(roxmltree::Document::parse(&xml).unwrap().root_element(), 64, &mut out);
            out
        };
        assert_eq!(text(40), "öncesonra");
        assert_eq!(text(500), "önce");
    }

    /// A UYAP document in the shape of the samples a law office sent: one text, and elements that point into it.
    #[test]
    fn a_uyap_document_becomes_markdown() {
        // the text, as the editor keeps it: every paragraph ends with a line feed of its own run; "ş" and "İ" are one UTF-16 unit
        // each and "😀" two, so the offsets below are units, not bytes and not characters
        let text = "Esas No: 2026/1\nderin\nBAŞLIK\nDAVACI\t: Ali 😀 Veli\nSilinen söz kalır\nbir\naçıklama\niki\nalt\nmadde\n\u{200b}\nA\nB\nC\n\u{200b}\nİkinci sayfa\n";
        let off = |needle: &str| text[..text.find(needle).unwrap()].encode_utf16().count();
        let len = |s: &str| s.encode_utf16().count();
        let run = |s: &str, more: &str| format!(r#"<content resolver="hvl-default" {more} startOffset="{}" length="{}"/>"#, off(s), len(s));
        let content = format!(
            r#"<?xml version="1.0" encoding="UTF-8" ?>

<template format_id="1.8" >
<content><![CDATA[{text}]]></content><properties><pageFormat mediaSizeName="1"/></properties>
<elements resolver="hvl-default" >
<header startPage="2"><paragraph>{}</paragraph></header>
<paragraph Numbered="true" ListLevel="3" ListId="4">{}</paragraph>
<paragraph Alignment="1">{}</paragraph>
<paragraph>{}<tab resolver="hvl-default" startOffset="{}" length="1"/>{}</paragraph>
<paragraph>{}{}</paragraph>
<paragraph Numbered="true" NumberType="NUMBER_TYPE_NUMBER_TRE" ListLevel="1" ListId="7">{}</paragraph>
<paragraph>{}</paragraph>
<paragraph Numbered="true" NumberType="NUMBER_TYPE_NUMBER_TRE" ListLevel="1" ListId="7">{}</paragraph>
<paragraph Numbered="true" NumberType="NUMBER_TYPE_NUMBER_TRE" ListLevel="2" ListId="7">{}</paragraph>
<paragraph Bulleted="true" BulletType="BULLET_TYPE_ELLIPSE" ListLevel="1" ListId="9">{}</paragraph>
<table tableName="Sabit" columnCount="2" columnSpans="170,100"><row rowType="dataRow"><cell><paragraph>{}</paragraph></cell><cell><paragraph>{}</paragraph></cell></row><row columnSpans="270"><cell><paragraph>{}</paragraph></cell></row></table>
<page-break><paragraph></paragraph></page-break>
<paragraph>{}</paragraph>
<footer pageNumber-spec="x"><paragraph></paragraph></footer>
</elements>
<styles><style name="default" family="Dialog" size="12" /></styles>
</template>"#,
            run("Esas No: 2026/1", ""),
            run("derin", ""),
            run("BAŞLIK", r#"bold="true""#),
            run("DAVACI", r#"bold="true" underline="true""#),
            off("\t"),
            run(": Ali 😀 Veli", ""),
            run("Silinen söz", r#"strikethrough="true""#),
            run(" kalır", r#"italic="true""#),
            run("bir", ""),
            run("açıklama", ""),
            run("iki", ""),
            run("alt", ""),
            run("madde", ""),
            run("A", ""),
            run("B", r#"bold="true""#),
            run("C", ""),
            run("İkinci sayfa", ""),
        );
        let notes = r#"<?xml version="1.0" encoding="UTF-8" ?>
<template format_id="1.8" ><content><![CDATA[Bu kısım önemli
]]></content>
<elements resolver="hvl-default" ><comment type="1" strtOffs="3" endOffs="9" indx="0" time="1" usr="Deneme Büro"><paragraph><content startOffset="0" length="16"/></paragraph></comment></elements>
</template>"#;
        let p = tmp("a.udf");
        zip_of(&p, &[("content.xml", &content), ("comments.xml", notes), ("sign.sgn", "x")]);
        assert_eq!(kind_of("udf", b"PK\x03\x04"), Some(Kind::Udf));
        assert_eq!(kind_of("udf", b"not a zip"), None);
        let Doc::Markdown(md) = read(&p, Kind::Udf, &|s| s.to_string()).unwrap() else { panic!() };
        assert_eq!(
            md,
            "Esas No: 2026/1\n\n1. derin\n\n**BAŞLIK**\n\n**DAVACI**\t: Ali 😀 Veli\n\n~~Silinen söz~~ *kalır*\n\n1. bir\n\naçıklama\n\n2. iki\n\n   1. alt\n\n- madde\n\n| A | **B** |\n| --- | --- |\n| C |  |\n\n---\n\nİkinci sayfa\n\n### Notlar\n\n- **Deneme Büro:** Bu kısım önemli\n\n*Belgede bir imza var (doğrulanmadı)*\n\n"
        );
        // no notes and no signature: neither is said; a zip that is no UYAP document says so and does not panic
        let p = tmp("b.udf");
        zip_of(&p, &[("content.xml", &content)]);
        let Doc::Markdown(md) = read(&p, Kind::Udf, &|s| s.to_string()).unwrap() else { panic!() };
        assert!(md.ends_with("İkinci sayfa\n\n"), "{md}");
        let p = tmp("c.udf");
        zip_of(&p, &[("content.xml", "<template><elements/></template>"), ("other.xml", "<a/>")]);
        assert!(read(&p, Kind::Udf, &|s| s.to_string()).is_err());
        // an element that points past the end of the text gives what there is
        let p = tmp("d.udf");
        zip_of(&p, &[("content.xml", r#"<template><content><![CDATA[kısa]]></content><elements><paragraph><content startOffset="2" length="900"/></paragraph><paragraph><content startOffset="900" length="5"/></paragraph></elements></template>"#)]);
        let Doc::Markdown(md) = read(&p, Kind::Udf, &|s| s.to_string()).unwrap() else { panic!() };
        assert_eq!(md, "sa\n\n");
    }

    #[test]
    fn rtf_steps_over_the_bytes_of_a_picture() {
        assert_eq!(rtf(b"{\\rtf1\\ansi before {\\pict\\wmetafile8\\bin12 }}\\b x}\x00{\xff\\y}after}"), "before after\n\n");
        // a picture that says it is longer than the file
        assert_eq!(rtf(br"{\rtf1\ansi text{\pict\bin2000000000 abc}}"), "text\n\n");
    }

    #[test]
    fn rtf_leaves_out_what_word_does_not_show() {
        assert_eq!(rtf(br"{\rtf1\ansi price {\v internal \u351?\'e9 note}100\v secret\v0  EUR}"), "price 100 EUR\n\n");
        assert_eq!(rtf(br"{\rtf1\ansi {\deleted\revauthdel1 old }{\revised new} text}"), "new text\n\n");
        // \plain ends it too, and a paragraph that follows is there
        assert_eq!(rtf(br"{\rtf1\ansi a\v b\plain c\par d}"), "ac\n\nd\n\n");
    }

    #[test]
    fn rtf_becomes_markdown() {
        let src = br"{\rtf1\ansi\ansicpg1254\deff0{\fonttbl{\f0 Arial;}}{\colortbl;\red0\green0\blue0;}{\*\generator Riched20;}\pard Merhaba {\b kal\'fdn} ve {\i e\u287?ik}\par \'dd\'fe \u8364?5 \{tamam\}\line ikinci sat\u305?r\par}";
        let md = rtf(src);
        assert_eq!(md, "Merhaba **kalın** ve *eğik*\n\nİş €5 {tamam}  \nikinci satır\n\n");
        assert_eq!(kind_of("rtf", br"{\rtf1\ansi"), Some(Kind::Rtf));
    }

    #[test]
    fn rtf_keeps_the_hyphens_and_spaces_that_do_not_break() {
        assert_eq!(rtf(br"{\rtf1\ansi e\_mail, 0532\_123, co\-operate}"), "e-mail, 0532-123, cooperate\n\n");
        assert_eq!(rtf(br"{\rtf1\ansi a\emspace b\enspace c\qmspace d}"), "a\u{2003}b\u{2002}c\u{2005}d\n\n");
    }

    #[test]
    fn rtf_has_its_emoji_and_the_letters_of_two_bytes() {
        // an emoji is two \u, each with its own stand-in
        assert_eq!(rtf(br"{\rtf1\ansi\ansicpg1252 ok \u-10179?\u-8704? \u55357\'3f\u56397\'3f!}"), "ok 😀 👍!\n\n");
        // Japanese, Simplified Chinese, Korean and Traditional Chinese; the second byte can be a plain letter ("表" is 95 5C)
        assert_eq!(rtf(br"{\rtf1\ansi\ansicpg932 \'93\'fa\'96\'7b \'83A\'95\'5c\'b1a}"), "日本 ア表ｱa\n\n");
        assert_eq!(rtf(br"{\rtf1\ansi\ansicpg936 \'d6\'d0\'ce\'c4 abc}"), "中文 abc\n\n");
        assert_eq!(rtf(br"{\rtf1\ansi\ansicpg949 \'c7\'d1\'b1\'db}"), "한글\n\n");
        assert_eq!(rtf(b"{\\rtf1\\ansi\\ansicpg950 \xa4\xa4\xa4\xe5}"), "中文\n\n");
        // with both of them, the stand-in of two bytes is left out whole
        assert_eq!(rtf(br"{\rtf1\ansi\ansicpg932\uc2 \u26085\'93\'fa\u26412\'96\'7b.}"), "日本.\n\n");
    }

    #[test]
    fn rtf_letters_are_read_as_their_font_has_them() {
        // as WordPad writes it: the document is Western, the Russian and Greek words are in fonts of their own
        let fonts = r"{\rtf1\ansi\ansicpg1252\deff0{\fonttbl{\f0\fnil\fcharset0 Calibri;}{\f1\fnil\fcharset204 Calibri;}{\f2\fnil\fcharset161 Calibri;}{\f3\fnil\fcharset128 MS Gothic;}}";
        let text = r"\f0 caf\'e9 \f1\'cf\'f0\'e8\'e2\'e5\'f2 {\f2\'e1\'e2} \'e4\'e0 \f3\'93\'fa\plain  \'e9}";
        assert_eq!(rtf(format!("{fonts}{text}").as_bytes()), "café Привет αβ да 日 é\n\n");
        // the font the document starts with
        assert_eq!(rtf(br"{\rtf1\ansi\deff3{\fonttbl{\f3\fcharset238 Arial;}}\'b3\'f3d\'9f}"), "łódź\n\n");
        // a Western font leaves the document's code page alone
        assert_eq!(rtf(br"{\rtf1\ansi\ansicpg1254{\fonttbl{\f0\fcharset0 Arial;}}\f0 \'fe}"), "ş\n\n");
    }

    #[test]
    fn html_loses_scripts_and_keeps_its_encoding() {
        let page = b"<html><head><meta charset=\"windows-1254\"><style>p{color:red}</style></head><body><SCRIPT>alert(1)</SCRIPT><p>\xdd\xfe <styles>x</styles></p></body></html>";
        let out = html(page);
        assert!(!out.to_lowercase().contains("alert") && !out.contains("color:red"), "{out}");
        assert!(out.contains("<p>İş <styles>x</styles></p>"), "{out}");
        // UTF-8 by default
        assert!(html("<p>çğ</p>".as_bytes()).contains("çğ"));
        // an old page that does not name its encoding
        assert_eq!(html(b"<html><body><p>\xddstanbul'da ya\xf0mur ya\xf0\xfdyor, \xe7ok g\xfczel</p></body></html>"), "<html><body><p>İstanbul'da yağmur yağıyor, çok güzel</p></body></html>");
    }
}
