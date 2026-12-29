//! Documents: the converter's family of word-processor and book files (the maintainer's "support everything" for documents, 2026-12-10).
//! Every source is read into one small model ([`Document`]: headings, paragraphs with bold / italic / code / links, lists, code
//! blocks, quotes, tables, rules and pictures) and every target is written from it, so a new pair costs one reader or one writer:
//!
//! * TXT, Markdown, HTML → PDF, DOCX (our own PDF writer in `pdf.rs`, our own DOCX writer in `doc_write.rs`);
//! * DOCX, EPUB, ODT → PDF, TXT, Markdown, HTML. The PDF is the document's text set again on A4 pages by our own writer (headings,
//!   lists, tables, pictures), NOT the pages the word processor would print: [`LAYOUT_NOTE`] says so beside every such result.
//!
//! What a pair cannot keep is said, not hidden: [`Converted::notes`] lists it ("3 pictures were left out", "headers and footers are
//! not carried"), and the interface and the command line show those words beside the result. Page layout of a word-processor file
//! (columns, floating shapes, headers, footers, comments) is never claimed to be kept.

use std::path::{Path, PathBuf};

use anyhow::Context;

/// A text format of the document family, source or target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocFormat {
    Txt,
    Md,
    Html,
    Docx,
    Epub,
    Odt,
    Pdf,
}

impl DocFormat {
    /// The format of an extension (lower case, no dot), when it is one this family reads.
    pub fn source_of_ext(ext: &str) -> Option<DocFormat> {
        match ext {
            "txt" | "text" => Some(DocFormat::Txt),
            "md" | "markdown" => Some(DocFormat::Md),
            "html" | "htm" | "xhtml" => Some(DocFormat::Html),
            "docx" => Some(DocFormat::Docx),
            "epub" => Some(DocFormat::Epub),
            "odt" => Some(DocFormat::Odt),
            _ => None,
        }
    }

    pub fn ext(self) -> &'static str {
        match self {
            DocFormat::Txt => "txt",
            DocFormat::Md => "md",
            DocFormat::Html => "html",
            DocFormat::Docx => "docx",
            DocFormat::Epub => "epub",
            DocFormat::Odt => "odt",
            DocFormat::Pdf => "pdf",
        }
    }

    /// The name in the interface (the same in every language).
    pub fn label(self) -> &'static str {
        match self {
            DocFormat::Txt => "TXT",
            DocFormat::Md => "Markdown",
            DocFormat::Html => "HTML",
            DocFormat::Docx => "DOCX",
            DocFormat::Epub => "EPUB",
            DocFormat::Odt => "ODT",
            DocFormat::Pdf => "PDF",
        }
    }

    /// What a file of this format can be turned into by this family (TXT, Markdown and HTML into one another is `text.rs`'s).
    fn targets(self) -> &'static [DocFormat] {
        match self {
            DocFormat::Txt | DocFormat::Md | DocFormat::Html => &[DocFormat::Pdf, DocFormat::Docx],
            DocFormat::Docx | DocFormat::Epub | DocFormat::Odt => &[DocFormat::Pdf, DocFormat::Txt, DocFormat::Md, DocFormat::Html],
            DocFormat::Pdf => &[],
        }
    }
}

/// Said beside a PDF made from a word-processor file or a book: it is not a print of the source's pages.
pub const LAYOUT_NOTE: &str = "the page layout of the source is not kept: the text is set again on A4 pages";

/// The targets of this family for a selection of files with these extensions (lower case, no dot): the ones every file can be turned
/// into. Nothing when the selection is empty or one of the files is not read by this family.
pub fn document_targets<'a>(exts: impl IntoIterator<Item = &'a str>) -> Vec<DocFormat> {
    let mut common: Option<Vec<DocFormat>> = None;
    for ext in exts {
        let Some(f) = DocFormat::source_of_ext(ext) else { return Vec::new() };
        common = Some(match common {
            None => f.targets().to_vec(),
            Some(so_far) => so_far.into_iter().filter(|t| f.targets().contains(t)).collect(),
        });
    }
    common.unwrap_or_default()
}

/// Whether a file with this extension is one only this family reads (a word-processor file or a book, not plain text).
pub fn is_document_source(ext: &str) -> bool {
    matches!(DocFormat::source_of_ext(ext), Some(DocFormat::Docx | DocFormat::Epub | DocFormat::Odt))
}

/// A picture inside a document: PNG or JPEG bytes (anything else was turned into PNG when it was read).
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub data: Vec<u8>,
    /// `"png"` or `"jpg"`.
    pub ext: &'static str,
    pub width: u32,
    pub height: u32,
    pub alt: String,
}

/// Whether text stands above the line (the 2 of `10²`), below it (the 2 of `H₂O`) or on it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Level {
    #[default]
    Line,
    Above,
    Below,
}

impl Level {
    /// `text` of this level for a plain text: `10` and a raised `2` are `10²`, not `102`. Text that has no such signs (the `st` of
    /// `1st`) stays as it is.
    pub(crate) fn signs(self, text: &str) -> String {
        let (from, to) = match self {
            Level::Line => return text.to_string(),
            Level::Above => ("0123456789+-\u{2212}=()nixy", "⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻⁻⁼⁽⁾ⁿⁱˣʸ"),
            Level::Below => ("0123456789+-\u{2212}=()nix", "₀₁₂₃₄₅₆₇₈₉₊₋₋₌₍₎ₙᵢₓ"),
        };
        let sign = |c: char| if " ,.\n".contains(c) { Some(c) } else { from.chars().position(|f| f == c).and_then(|i| to.chars().nth(i)) };
        text.chars().map(sign).collect::<Option<String>>().unwrap_or_else(|| text.to_string())
    }
}

/// A run of text with one look.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    /// Crossed out: words that no longer count.
    pub strike: bool,
    pub level: Level,
    pub link: Option<String>,
}

impl Span {
    pub fn plain(text: impl Into<String>) -> Span {
        Span { text: text.into(), ..Span::default() }
    }

    /// A hard line break inside a paragraph.
    pub fn line_break() -> Span {
        Span::plain("\n")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Heading(u8, Vec<Span>),
    Para(Vec<Span>),
    List { ordered: bool, start: u32, items: Vec<Vec<Block>> },
    Code(String),
    Quote(Vec<Block>),
    /// Rows of cells of text; the first row is a header when `header`.
    Table { rows: Vec<Vec<Vec<Span>>>, header: bool },
    Rule,
    Image(Image),
}

/// What a source was read into.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Document {
    pub title: String,
    pub blocks: Vec<Block>,
    /// The source page was wider than it was tall (a landscape Word or OpenDocument page): a PDF made from it
    /// is set on landscape A4 pages instead of portrait ones (issue 4060).
    pub landscape: bool,
    /// What the reader could not keep (said once each, with counts).
    pub notes: Vec<String>,
}

/// The result of one file's conversion.
#[derive(Debug)]
pub struct Converted {
    pub files: Vec<PathBuf>,
    /// What was not kept, in words for the person; empty when everything was.
    pub notes: Vec<String>,
}

/// A source file larger than this is not read (it is read whole, and a word-processor file inflates).
pub const MAX_DOC_BYTES: u64 = 256 * 1024 * 1024;

/// Reads the file `source` (of the format its extension says) into a [`Document`].
pub fn read_document(source: &Path) -> anyhow::Result<Document> {
    let from = DocFormat::source_of_ext(&crate::ext_of(source)).ok_or_else(|| anyhow::anyhow!("{} is not a document the converter takes", source.display()))?;
    let size = std::fs::metadata(source).with_context(|| source.display().to_string())?.len();
    anyhow::ensure!(size <= MAX_DOC_BYTES, "the file is larger than {} MB", MAX_DOC_BYTES / 1024 / 1024);
    let title = source.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let dir = source.parent().unwrap_or_else(|| Path::new("."));
    let mut doc = match from {
        DocFormat::Txt => crate::doc_read::plain(&crate::text::decode_text(&std::fs::read(source)?)),
        DocFormat::Md => crate::doc_read::markdown(&crate::text::decode_text(&std::fs::read(source)?), Some(dir)),
        DocFormat::Html => crate::doc_read::html(&crate::text::decode_text(&std::fs::read(source)?), Some(dir)),
        DocFormat::Docx => crate::doc_read::docx(&std::fs::read(source)?)?,
        DocFormat::Epub => crate::doc_read::epub(&std::fs::read(source)?)?,
        DocFormat::Odt => crate::doc_read::odt(&std::fs::read(source)?)?,
        DocFormat::Pdf => anyhow::bail!("PDF is read by the system's own renderer, not as a document"),
    };
    if doc.title.is_empty() {
        doc.title = title;
    }
    Ok(doc)
}

/// Writes `doc` as format `to` into bytes. The notes the writer adds (what the target cannot hold) are appended to `notes`.
pub fn write_document(doc: &Document, to: DocFormat, notes: &mut Vec<String>) -> anyhow::Result<Vec<u8>> {
    write_document_with_template(doc, to, None, notes)
}

/// [`write_document`], with a reference `.docx` template for DOCX output (`None`: the built-in layout). The template is ignored
/// for every other target.
pub fn write_document_with_template(doc: &Document, to: DocFormat, docx_template: Option<&Path>, notes: &mut Vec<String>) -> anyhow::Result<Vec<u8>> {
    match to {
        DocFormat::Txt => Ok(crate::doc_write::txt(doc, notes).into_bytes()),
        DocFormat::Md => Ok(crate::doc_write::markdown(doc, notes).into_bytes()),
        DocFormat::Html => Ok(crate::doc_write::html(doc).into_bytes()),
        DocFormat::Docx => match docx_template.filter(|p| !p.as_os_str().is_empty()) {
            Some(path) => {
                let template = std::fs::read(path).with_context(|| format!("the DOCX template {} could not be read", path.display()))?;
                crate::doc_write::docx_with_template(doc, Some(&template), notes)
            }
            None => crate::doc_write::docx(doc, notes),
        },
        DocFormat::Pdf => {
            let fonts = crate::pdf::system_fonts().context("no font was found to write the PDF with (Segoe UI or Arial in the Windows fonts folder)")?;
            crate::pdf::document_pdf(doc, &fonts, notes)
        }
        DocFormat::Epub | DocFormat::Odt => anyhow::bail!("{} cannot be written by the converter", to.label()),
    }
}

/// One document file converted: `source` read, written as `to` next to it under a free name. Gives the new file and what was not kept.
pub fn convert_document_file(source: &Path, to: DocFormat) -> anyhow::Result<Converted> {
    convert_document_file_with_template(source, to, None)
}

/// [`convert_document_file`], with a reference `.docx` template for DOCX output (ignored for every other target).
pub fn convert_document_file_with_template(source: &Path, to: DocFormat, docx_template: Option<&Path>) -> anyhow::Result<Converted> {
    anyhow::ensure!(
        DocFormat::source_of_ext(&crate::ext_of(source)).is_some_and(|f| f.targets().contains(&to)),
        "{} cannot be turned into {}",
        source.display(),
        to.label()
    );
    // (the readers and writers walk the document recursively: a file made to be deeply nested must not overflow the stack of the
    // thread that runs the job, and a stack overflow cannot be caught, it ends the program. The walk gets a stack of its own, big
    // enough for the depth the readers allow, and a panic in it is this file's error)
    let from = source.to_path_buf();
    let template = if to == DocFormat::Docx { docx_template.map(Path::to_path_buf) } else { None };
    let (bytes, notes) = std::thread::Builder::new()
        .name("rf-convert-document".into())
        .stack_size(128 * 1024 * 1024)
        .spawn(move || -> anyhow::Result<(Vec<u8>, Vec<String>)> {
            let mut doc = read_document(&from)?;
            let mut notes = std::mem::take(&mut doc.notes);
            if to == DocFormat::Pdf && is_document_source(&crate::ext_of(&from)) {
                notes.insert(0, LAYOUT_NOTE.to_string());
            }
            let bytes = write_document_with_template(&doc, to, template.as_deref(), &mut notes)?;
            Ok((bytes, notes))
        })?
        .join()
        .map_err(|_| anyhow::anyhow!("the file could not be read"))??;
    let dir = source.parent().ok_or_else(|| anyhow::anyhow!("{} has no folder", source.display()))?;
    let path = crate::write_new(dir, &crate::target_name(source, to.ext()), &bytes)?;
    Ok(Converted { files: vec![path], notes })
}

/// The text of spans, as one string (breaks as line ends).
pub fn spans_text(spans: &[Span]) -> String {
    spans.iter().map(|s| s.text.as_str()).collect()
}

/// The number-aware order a selection's pictures go into a PDF in: "img2" before "img10", case ignored.
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let a: Vec<char> = a.chars().flat_map(char::to_lowercase).collect();
    let b: Vec<char> = b.chars().flat_map(char::to_lowercase).collect();
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if a[i].is_ascii_digit() && b[j].is_ascii_digit() {
            let run = |v: &[char], from: usize| v[from..].iter().take_while(|c| c.is_ascii_digit()).count();
            let (la, lb) = (run(&a, i), run(&b, j));
            let na: String = a[i..i + la].iter().collect();
            let nb: String = b[j..j + lb].iter().collect();
            let (ta, tb) = (na.trim_start_matches('0'), nb.trim_start_matches('0'));
            let ord = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
            if ord != Ordering::Equal {
                return ord;
            }
            i += la;
            j += lb;
        } else {
            if a[i] != b[j] {
                return a[i].cmp(&b[j]);
            }
            i += 1;
            j += 1;
        }
    }
    (a.len() - i).cmp(&(b.len() - j))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_in_a_heading_is_kept() {
        let dir = tmp("logo");
        std::fs::write(dir.join("logo.png"), png(9, 5)).unwrap();
        let d = crate::doc_read::html("<h1><img src=\"logo.png\" alt=\"\"> Name</h1><p>text", Some(&dir));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(matches!(&d.blocks[..], [Block::Image(i), Block::Heading(1, s), Block::Para(_)] if i.width == 9 && spans_text(s) == "Name"), "{:?}", d.blocks);
    }

    #[test]
    fn a_numbered_odt_list_goes_on_after_a_paragraph() {
        use std::io::Write as _;
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        z.start_file("content.xml", zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(b"<o:c xmlns:o=\"o\" xmlns:t=\"t\" xmlns:s=\"s\"><t:list-style s:name=\"L\"><t:list-level-style-number t:level=\"1\"/></t:list-style><t:list-style s:name=\"M\"><t:list-level-style-number t:level=\"1\" t:start-value=\"5\"/></t:list-style><o:text><t:list t:style-name=\"L\"><t:list-item><t:p>a</t:p></t:list-item><t:list-item><t:p>b</t:p></t:list-item></t:list><t:p>note</t:p><t:list t:style-name=\"L\" t:continue-numbering=\"true\"><t:list-item><t:p>c</t:p></t:list-item></t:list><t:p>new</t:p><t:list t:style-name=\"L\"><t:list-item><t:p>d</t:p></t:list-item></t:list><t:list t:style-name=\"M\"><t:list-item><t:p>e</t:p></t:list-item></t:list><t:list t:style-name=\"L\"><t:list-item t:start-value=\"9\"><t:p>f</t:p></t:list-item></t:list></o:text></o:c>").unwrap();
        let d = crate::doc_read::odt(&z.finish().unwrap().into_inner()).unwrap();
        let starts: Vec<u32> = d.blocks.iter().filter_map(|b| if let Block::List { start, .. } = b { Some(*start) } else { None }).collect();
        assert_eq!(starts, [1, 3, 1, 5, 9]);
    }

    #[test]
    fn targets_follow_the_source_and_a_mixed_selection_gets_what_all_share() {
        assert_eq!(document_targets(["md"]), [DocFormat::Pdf, DocFormat::Docx]);
        assert_eq!(document_targets(["docx"]), [DocFormat::Pdf, DocFormat::Txt, DocFormat::Md, DocFormat::Html]);
        assert_eq!(document_targets(["epub", "docx"]), [DocFormat::Pdf, DocFormat::Txt, DocFormat::Md, DocFormat::Html]);
        assert_eq!(document_targets(["odt", "epub"]), [DocFormat::Pdf, DocFormat::Txt, DocFormat::Md, DocFormat::Html]);
        assert_eq!(document_targets(["md", "docx"]), [DocFormat::Pdf], "a note and a Word file can both become a PDF");
        assert!(document_targets(["md", "png"]).is_empty());
        assert!(document_targets(Vec::<&str>::new()).is_empty());
    }

    #[test]
    fn code_keeps_its_indent_and_empty_lines_through_a_word_and_an_odt_file() {
        use std::io::Write as _;
        let code = "fn a() {\n    one();\n\n        two();\n}";
        let doc = Document { blocks: vec![Block::Code(code.into()), Block::Para(vec![Span::plain("end")])], ..Document::default() };
        let bytes = write_document(&doc, DocFormat::Docx, &mut Vec::new()).unwrap();
        let back = crate::doc_read::docx(&bytes).unwrap();
        assert!(matches!(&back.blocks[0], Block::Code(c) if c == code), "{:?}", back.blocks);
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        z.start_file("content.xml", zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(b"<o:c xmlns:o=\"o\" xmlns:t=\"t\" xmlns:s=\"s\"><s:style s:name=\"Preformatted_20_Text\" s:family=\"paragraph\"/><o:text><t:p t:style-name=\"Preformatted_20_Text\">if x:</t:p><t:p t:style-name=\"Preformatted_20_Text\"/><t:p t:style-name=\"Preformatted_20_Text\"><t:s t:c=\"4\"/>y()</t:p><t:p t:style-name=\"Preformatted_20_Text\"/><t:p>end</t:p></o:text></o:c>").unwrap();
        let odt = crate::doc_read::odt(&z.finish().unwrap().into_inner()).unwrap();
        assert!(matches!(&odt.blocks[..], [Block::Code(c), Block::Para(_)] if c == "if x:\n\n    y()"), "{:?}", odt.blocks);
    }

    #[test]
    fn the_cells_after_a_merged_one_stay_in_their_column_in_an_odt_file() {
        use std::io::Write as _;
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        z.start_file("content.xml", zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(b"<o:c xmlns:o=\"o\" xmlns:t=\"t\" xmlns:b=\"b\"><o:text><b:table><b:table-column/><b:table-row><b:table-cell b:number-columns-spanned=\"2\"><t:p>wide</t:p></b:table-cell><b:covered-table-cell/><b:table-cell><t:p>c</t:p></b:table-cell></b:table-row></b:table></o:text></o:c>").unwrap();
        let d = crate::doc_read::odt(&z.finish().unwrap().into_inner()).unwrap();
        let Block::Table { rows, .. } = &d.blocks[0] else { panic!("{:?}", d.blocks) };
        let text: Vec<String> = rows[0].iter().map(|c| spans_text(c)).collect();
        assert_eq!(text, ["wide", "", "c"]);
    }

    #[test]
    fn natural_order_puts_2_before_10() {
        let mut v = vec!["img10.png", "Img2.png", "img1.png", "img02b.png"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v, ["img1.png", "Img2.png", "img02b.png", "img10.png"]);
    }

    #[test]
    fn a_picture_in_a_heading_of_an_odt_file_is_kept() {
        use std::io::Write as _;
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        z.start_file("p.png", zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(&png(9, 5)).unwrap();
        z.start_file("content.xml", zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(b"<o:c xmlns:o=\"o\" xmlns:t=\"t\" xmlns:d=\"d\" xmlns:x=\"x\"><o:text><t:h t:outline-level=\"1\"><d:frame><d:image x:href=\"p.png\"/></d:frame>Name</t:h></o:text></o:c>").unwrap();
        let d = crate::doc_read::odt(&z.finish().unwrap().into_inner()).unwrap();
        assert!(matches!(&d.blocks[..], [Block::Image(i), Block::Heading(1, s)] if i.width == 9 && spans_text(s) == "Name"), "{:?}", d.blocks);
    }

    #[test]
    fn a_word_style_based_on_a_heading_is_a_heading() {
        use std::io::Write as _;
        let w = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"";
        let style = |id: &str, name: &str, more: &str| format!("<w:style w:styleId=\"{id}\"><w:name w:val=\"{name}\"/>{more}</w:style>");
        let based = |on: &str| format!("<w:basedOn w:val=\"{on}\"/>");
        let outline = |n: u8| format!("<w:pPr><w:outlineLvl w:val=\"{n}\"/></w:pPr>");
        let styles = [
            style("Heading2", "heading 2", &based("Normal")),
            style("Chapter", "Chapter", &based("Heading2")),
            style("Part", "Part", &(based("Normal") + &outline(0))),
            style("TOCHeading", "TOC Heading", &(based("Heading2") + &outline(9))),
            style("A", "A", &based("B")),
            style("B", "B", &based("A")),
        ];
        let p = |s: &str| format!("<w:p><w:pPr><w:pStyle w:val=\"{s}\"/></w:pPr><w:r><w:t>x</w:t></w:r></w:p>");
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let o = zip::write::SimpleFileOptions::default();
        z.start_file("word/styles.xml", o).unwrap();
        write!(z, "<w:styles {w}>{}</w:styles>", styles.concat()).unwrap();
        z.start_file("word/document.xml", o).unwrap();
        write!(z, "<w:document {w}><w:body>{}</w:body></w:document>", ["Chapter", "Part", "TOCHeading", "A"].map(p).concat()).unwrap();
        let d = crate::doc_read::docx(&z.finish().unwrap().into_inner()).unwrap();
        assert!(matches!(&d.blocks[..], [Block::Heading(2, _), Block::Heading(1, _), Block::Para(_), Block::Para(_)]), "{:?}", d.blocks);
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rf-convert-doc-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(w, h, image::Rgba([10, 120, 200, 255])).write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn a_numbered_word_list_goes_on_after_a_paragraph_and_another_begins_anew() {
        use std::io::Write as _;
        let w = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"";
        let item = |num: u32, level: u32, t: &str| format!("<w:p><w:pPr><w:numPr><w:ilvl w:val=\"{level}\"/><w:numId w:val=\"{num}\"/></w:numPr></w:pPr><w:r><w:t>{t}</w:t></w:r></w:p>");
        let body = [item(1, 0, "a"), item(1, 1, "a1"), item(1, 0, "b"), "<w:p><w:r><w:t>note</w:t></w:r></w:p>".into(), item(1, 0, "c"), item(1, 1, "c1"), item(2, 0, "x"), item(2, 0, "y")].concat();
        let level = |n: u32| format!("<w:lvl w:ilvl=\"{n}\"><w:start w:val=\"1\"/><w:numFmt w:val=\"decimal\"/></w:lvl>");
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let o = zip::write::SimpleFileOptions::default();
        z.start_file("word/numbering.xml", o).unwrap();
        write!(z, "<w:numbering {w}><w:abstractNum w:abstractNumId=\"7\">{}{}</w:abstractNum><w:num w:numId=\"1\"><w:abstractNumId w:val=\"7\"/></w:num><w:num w:numId=\"2\"><w:abstractNumId w:val=\"7\"/><w:lvlOverride w:ilvl=\"0\"><w:startOverride w:val=\"1\"/></w:lvlOverride></w:num></w:numbering>", level(0), level(1)).unwrap();
        z.start_file("word/document.xml", o).unwrap();
        write!(z, "<w:document {w}><w:body>{body}</w:body></w:document>").unwrap();
        let d = crate::doc_read::docx(&z.finish().unwrap().into_inner()).unwrap();
        fn starts(blocks: &[Block], out: &mut Vec<(u32, usize)>) {
            for b in blocks {
                if let Block::List { start, items, .. } = b {
                    out.push((*start, items.len()));
                    items.iter().for_each(|i| starts(i, out));
                }
            }
        }
        let mut found = Vec::new();
        starts(&d.blocks, &mut found);
        // a, b (with a1 inside) | c goes on as 3 (c1 inside begins at 1) | x, y begin at 1
        assert_eq!(found, [(1, 2), (1, 1), (3, 1), (1, 1), (1, 2)], "{:?}", d.blocks);
    }

    #[test]
    fn a_file_is_converted_beside_itself_with_its_picture_and_never_over_another() {
        let dir = tmp("file");
        std::fs::write(dir.join("pic.png"), png(30, 20)).unwrap();
        std::fs::write(dir.join("doc.md"), "# T

text ![a picture](pic.png) and ![web](https://example.com/x.png)
").unwrap();
        let made = convert_document_file(&dir.join("doc.md"), DocFormat::Docx).unwrap();
        assert_eq!(made.files, [dir.join("doc.docx")]);
        assert_eq!(made.notes, ["1 picture(s) that live on the web were not downloaded"]);
        let back = crate::doc_read::docx(&std::fs::read(&made.files[0]).unwrap()).unwrap();
        assert!(back.blocks.iter().any(|b| matches!(b, Block::Image(i) if i.width == 30 && i.height == 20 && i.alt == "a picture")));
        // a second run keeps the first result
        let again = convert_document_file(&dir.join("doc.md"), DocFormat::Docx).unwrap();
        assert_eq!(again.files, [dir.join("doc (2).docx")]);
        // a pair that is not offered is an error, and nothing is written for it
        assert!(convert_document_file(&dir.join("doc.md"), DocFormat::Epub).is_err());
        assert!(convert_document_file(&dir.join("doc.docx"), DocFormat::Docx).is_err());
        if crate::pdf::system_fonts().is_some() {
            let pdf = convert_document_file(&dir.join("doc.md"), DocFormat::Pdf).unwrap();
            assert!(std::fs::read(&pdf.files[0]).unwrap().starts_with(b"%PDF-1.5"));
            assert!(!pdf.notes.iter().any(|n| n == LAYOUT_NOTE), "a note's own layout is what the PDF has");
            // a Word file becomes a PDF too (the one made above), with the words that say it is not a print of its pages
            let from_word = convert_document_file(&dir.join("doc.docx"), DocFormat::Pdf).unwrap();
            assert_eq!(from_word.files, [dir.join("doc (2).pdf")]);
            assert!(std::fs::read(&from_word.files[0]).unwrap().starts_with(b"%PDF-1.5"));
            assert_eq!(from_word.notes.first().map(String::as_str), Some(LAYOUT_NOTE));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dots_under_numbers_in_an_odt_list_stay_dots() {
        use std::io::Write as _;
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        z.start_file("content.xml", zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(b"<o:c xmlns:o=\"o\" xmlns:t=\"t\" xmlns:s=\"s\"><t:list-style s:name=\"L1\"><t:list-level-style-number t:level=\"1\"/><t:list-level-style-bullet t:level=\"2\"/></t:list-style><o:text><t:list t:style-name=\"L1\"><t:list-item><t:p>one</t:p><t:list><t:list-item><t:p>dot</t:p></t:list-item></t:list></t:list-item></t:list></o:text></o:c>").unwrap();
        let d = crate::doc_read::odt(&z.finish().unwrap().into_inner()).unwrap();
        let Block::List { ordered: true, items, .. } = &d.blocks[0] else { panic!("{:?}", d.blocks) };
        assert!(matches!(&items[0][1], Block::List { ordered: false, .. }), "{:?}", d.blocks);
    }

    #[test]
    fn a_docx_template_carries_its_styles_theme_and_page_setup() {
        use std::io::{Read as _, Write as _};
        let dir = tmp("template");
        std::fs::write(dir.join("doc.md"), "# Title\n\nText **bold** and `code`.\n").unwrap();
        let template = {
            let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
            let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
            {
                let mut put = |n: &str, d: &str| {
                    z.start_file(n, o).unwrap();
                    z.write_all(d.as_bytes()).unwrap();
                };
                put("[Content_Types].xml", r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"/>"#);
                put("word/styles.xml", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Georgia" w:hAnsi="Georgia"/><w:sz w:val="28"/></w:rPr></w:rPrDefault></w:docDefaults><w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:rPr><w:color w:val="123456"/><w:sz w:val="56"/></w:rPr></w:style></w:styles>"#);
                put("word/document.xml", r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:sectPr><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="720" w:right="720" w:bottom="720" w:left="720" w:header="360" w:footer="360" w:gutter="0"/></w:sectPr></w:body></w:document>"#);
                put("word/theme/theme1.xml", r#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Custom"/>"#);
            }
            z.finish().unwrap().into_inner()
        };
        let template_path = dir.join("reference.docx");
        std::fs::write(&template_path, template).unwrap();
        let made = convert_document_file_with_template(&dir.join("doc.md"), DocFormat::Docx, Some(&template_path)).unwrap();
        let bytes = std::fs::read(&made.files[0]).unwrap();
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes.clone())).unwrap();
        let mut part = |name: &str| {
            let mut s = String::new();
            zip.by_name(name).unwrap().read_to_string(&mut s).unwrap();
            s
        };
        let styles = part("word/styles.xml");
        assert!(styles.contains("w:ascii=\"Georgia\""), "template defaults kept");
        assert!(styles.contains("w:color w:val=\"123456\""), "template heading style used");
        assert!(styles.contains("w:styleId=\"Code\""), "the built-in styles the template lacks are added");
        let doc = part("word/document.xml");
        assert!(doc.contains("w:w=\"12240\""), "template page size used");
        assert!(doc.contains("w:top=\"720\""), "template margins used");
        let rels = part("word/_rels/document.xml.rels");
        assert!(rels.contains("relationships/theme"), "theme related");
        assert!(zip.by_name("word/theme/theme1.xml").is_ok(), "theme part carried");
        let back = crate::doc_read::docx(&bytes).unwrap();
        assert!(matches!(&back.blocks[0], Block::Heading(1, s) if spans_text(s) == "Title"));
        // A template that is not a .docx fails the conversion with a reason instead of silently using the built-in layout.
        std::fs::write(dir.join("bad.docx"), b"not a zip").unwrap();
        let err = convert_document_file_with_template(&dir.join("doc.md"), DocFormat::Docx, Some(&dir.join("bad.docx"))).unwrap_err();
        assert!(format!("{err:#}").contains("template"), "{err:#}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A file of thousands of nested quotes or elements used to overflow the stack (which ends the whole program, uncatchable): it is
    /// read to a bounded depth and says so.
    #[test]
    fn a_file_nested_thousands_deep_is_converted_not_a_crash() {
        let dir = tmp("deep");
        std::fs::write(dir.join("q.md"), format!("{}deep
", "> ".repeat(5000))).unwrap();
        std::fs::write(dir.join("d.html"), format!("{}deep{}", "<div>".repeat(20000), "</div>".repeat(20000))).unwrap();
        let q = convert_document_file(&dir.join("q.md"), DocFormat::Docx).unwrap();
        assert!(q.notes.iter().any(|n| n.contains("nesting deeper")), "{:?}", q.notes);
        let d = convert_document_file(&dir.join("d.html"), DocFormat::Docx).unwrap();
        assert!(d.files[0].exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_caption_of_a_web_page_s_table_stands_above_it() {
        let d = crate::doc_read::html("<table><caption>Prices in <b>2026</b></caption><tr><td>1</td></tr></table>", None);
        assert!(matches!(&d.blocks[..], [Block::Para(s), Block::Table { .. }] if spans_text(s) == "Prices in 2026"), "{:?}", d.blocks);
    }

    #[test]
    fn an_epub_is_read_in_spine_order_with_its_picture_and_a_protected_one_is_refused() {
        use std::io::Write;
        let build = |encryption: Option<&str>| {
            let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
            let o = zip::write::SimpleFileOptions::default();
            let mut put = |n: &str, d: &[u8]| {
                z.start_file(n, o).unwrap();
                z.write_all(d).unwrap();
            };
            put("META-INF/container.xml", b"<container xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\"><rootfiles><rootfile full-path=\"OPS/book.opf\"/></rootfiles></container>");
            put("OPS/book.opf", b"<package xmlns=\"http://www.idpf.org/2007/opf\"><metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><dc:title>Book</dc:title></metadata><manifest><item id=\"b\" href=\"b.xhtml\" media-type=\"application/xhtml+xml\"/><item id=\"a\" href=\"a.xhtml\" media-type=\"application/xhtml+xml\"/></manifest><spine><itemref idref=\"a\"/><itemref idref=\"b\"/></spine></package>");
            put("OPS/a.xhtml", b"<html><body><h1>One</h1><p>first <img src=\"img/p%201.png\" alt=\"pic\"/></p><p><a href=\"b.xhtml#x\">next</a> <a href=\"https://a.com\">web</a></p></body></html>");
            put("OPS/b.xhtml", b"<html><body><p>second</p></body></html>");
            put("OPS/img/p 1.png", &png(8, 4));
            if let Some(e) = encryption {
                put("META-INF/encryption.xml", e.as_bytes());
            }
            z.finish().unwrap().into_inner()
        };
        let d = crate::doc_read::epub(&build(None)).unwrap();
        assert_eq!(d.title, "Book");
        assert!(matches!(&d.blocks[0], Block::Heading(1, s) if spans_text(s) == "One"));
        assert!(matches!(&d.blocks[2], Block::Image(i) if i.width == 8));
        assert!(matches!(d.blocks.last(), Some(Block::Para(s)) if spans_text(s) == "second"));
        let Block::Para(p) = &d.blocks[3] else { panic!("{:?}", d.blocks) };
        let links: Vec<_> = p.iter().filter_map(|s| s.link.as_deref()).collect();
        assert_eq!((spans_text(p).as_str(), &links[..]), ("next web", &["https://a.com"][..]), "a link to another chapter leads nowhere in the new file");
        let fonts_only = "<encryption xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\"><EncryptedData xmlns=\"http://www.w3.org/2001/04/xmlenc#\"><EncryptionMethod Algorithm=\"http://www.idpf.org/2008/embedding\"/></EncryptedData></encryption>";
        assert!(crate::doc_read::epub(&build(Some(fonts_only))).is_ok(), "scrambled fonts are no protection");
        let drm = fonts_only.replace("http://www.idpf.org/2008/embedding", "http://www.w3.org/2001/04/xmlenc#aes128-cbc");
        let e = crate::doc_read::epub(&build(Some(&drm))).unwrap_err();
        assert!(format!("{e:#}").contains("protected"), "{e:#}");
    }

    #[test]
    fn raised_and_lowered_text_of_an_odt_file_keeps_its_level() {
        use std::io::Write;
        for (position, level) in [("super 58%", Level::Above), ("33% 58%", Level::Above), ("sub 58%", Level::Below), ("-33% 58%", Level::Below), ("0% 100%", Level::Line)] {
            let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
            z.start_file("content.xml", zip::write::SimpleFileOptions::default()).unwrap();
            write!(z, r#"<o:document-content xmlns:o="o" xmlns:t="t" xmlns:s="s"><s:style s:name="T1"><s:text-properties s:text-position="{position}"/></s:style><o:body><o:text><t:p><t:span t:style-name="T1">2</t:span></t:p></o:text></o:body></o:document-content>"#).unwrap();
            let doc = crate::doc_read::odt(&z.finish().unwrap().into_inner()).unwrap();
            assert_eq!(doc.blocks, [Block::Para(vec![Span { text: "2".into(), level, ..Span::default() }])], "{position}");
        }
    }

    #[test]
    fn crossed_out_words_of_an_odt_file_stay_crossed_out() {
        use std::io::Write;
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        z.start_file("content.xml", zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(br#"<o:document-content xmlns:o="o" xmlns:t="t" xmlns:s="s"><s:style s:name="T1"><s:text-properties s:text-line-through-style="solid"/></s:style><s:style s:name="T2"><s:text-properties s:text-line-through-style="none"/></s:style><o:body><o:text><t:p><t:span t:style-name="T1">20</t:span><t:span t:style-name="T2"> 15</t:span></t:p></o:text></o:body></o:document-content>"#).unwrap();
        let doc = crate::doc_read::odt(&z.finish().unwrap().into_inner()).unwrap();
        assert_eq!(doc.blocks, [Block::Para(vec![Span { text: "20".into(), strike: true, ..Span::default() }, Span::plain(" 15")])]);
    }
}
