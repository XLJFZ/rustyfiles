//! Name matching for the searches: case-folded substrings, `*`/`?` globs and `ext:` words. Plain Rust, so the Linux build
//! uses this very file for its own walk (crates/rf-linux/src/search.rs) and both find the same names.

/// Case-folded for matching, through the shared search folding: dotless ı counts as i, the other
/// Turkish letters as their plain ones ("sarki" finds "Şarkı"), and Arabic vocalization, Tatweel
/// and decomposed names fold the way the folder filter folds them, so a name found there is found
/// here too.
pub(crate) fn fold(s: &str) -> Vec<char> {
    rf_core::entry::fold_search_chars(s)
}

pub enum Matcher {
    All,
    Substr {
        chars: Vec<char>,
        ascii: Option<Vec<u8>>,
    },
    Glob {
        chars: Vec<char>,
        ascii: Option<Vec<u8>>,
    },
    /// `ext:pdf` words in the text: the extension is one of those, and the name matches what the other words ask.
    Ext(Box<Matcher>, rf_core::namefilter::NameFilter),
}

impl Matcher {
    pub fn new(pattern: &str) -> Self {
        if rf_core::namefilter::has_ext_word(pattern) {
            let f = rf_core::namefilter::parse(pattern);
            return Matcher::Ext(Box::new(Matcher::new(&f.name)), f);
        }
        let chars = fold(pattern.trim());
        // Like the folder filter, keep names without a dot when Enter searches subfolders.
        if chars.is_empty() || chars == ['*', '.', '*'] {
            Matcher::All
        } else {
            // Every ASCII char produced by `fold` is already lowercase, so an ASCII filename can
            // be matched directly against raw bytes without allocating a `Vec<char>`.
            let ascii = chars.iter().all(|c| c.is_ascii()).then(|| chars.iter().map(|&c| c as u8).collect());
            if chars.iter().any(|&c| c == '*' || c == '?') {
                Matcher::Glob { chars, ascii }
            } else {
                Matcher::Substr { chars, ascii }
            }
        }
    }

    pub fn is_match(&self, name: &str) -> bool {
        match self {
            Matcher::All => true,
            Matcher::Substr { chars, ascii } => {
                if name.is_ascii() {
                    return match ascii {
                        Some(p) => contains_ascii_lower(name.as_bytes(), p),
                        None => false,
                    };
                }
                let n = fold(name);
                n.len() >= chars.len() && n.windows(chars.len()).any(|w| w == chars.as_slice())
            }
            Matcher::Glob { chars, ascii } => {
                if name.is_ascii() {
                    return match ascii {
                        Some(p) => glob_match_ascii(p, name.as_bytes()),
                        None => false,
                    };
                }
                glob_match(chars, &fold(name))
            }
            Matcher::Ext(m, f) => f.ext_ok(name) && m.is_match(name),
        }
    }
}

/// Case-insensitive substring check for an ASCII `haystack` against a lowercase ASCII `needle`.
fn contains_ascii_lower(haystack: &[u8], needle: &[u8]) -> bool {
    let Some((&first, rest)) = needle.split_first() else {
        return true;
    };
    if haystack.len() < needle.len() {
        return false;
    }
    let first_upper = first.to_ascii_uppercase();
    let end = haystack.len() - rest.len();
    for i in 0..end {
        let b = haystack[i];
        if (b == first || b == first_upper) && haystack[i + 1..i + 1 + rest.len()].eq_ignore_ascii_case(rest) {
            return true;
        }
    }
    false
}

/// `*` = any run (including empty), `?` = exactly one byte. Case-insensitive for an ASCII `n`
/// against a lowercase ASCII `p`.
fn glob_match_ascii(p: &[u8], n: &[u8]) -> bool {
    let (mut pi, mut ni) = (0, 0);
    let (mut star, mut mark) = (usize::MAX, 0);
    while ni < n.len() {
        if pi < p.len() && p[pi] == b'*' {
            star = pi;
            mark = ni;
            pi += 1;
        } else if pi < p.len() && (p[pi] == b'?' || p[pi] == n[ni].to_ascii_lowercase()) {
            pi += 1;
            ni += 1;
        } else if star != usize::MAX {
            pi = star + 1;
            mark += 1;
            ni = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == b'*' {
        pi += 1;
    }
    pi == p.len()
}

/// `*` = any run (including empty), `?` = exactly one char. Iterative with backtracking.
pub(crate) fn glob_match(p: &[char], n: &[char]) -> bool {
    let (mut pi, mut ni) = (0, 0);
    let (mut star, mut mark) = (usize::MAX, 0);
    while ni < n.len() {
        if pi < p.len() && p[pi] == '*' {
            star = pi;
            mark = ni;
            pi += 1;
        } else if pi < p.len() && (p[pi] == '?' || p[pi] == n[ni]) {
            pi += 1;
            ni += 1;
        } else if star != usize::MAX {
            pi = star + 1;
            mark += 1;
            ni = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pre-change reference matcher (always allocates `Vec<char>` via `fold`).
    fn reference_is_match(pattern: &str, name: &str) -> bool {
        if rf_core::namefilter::has_ext_word(pattern) {
            let f = rf_core::namefilter::parse(pattern);
            return f.ext_ok(name) && reference_is_match(&f.name, name);
        }
        let p = fold(pattern.trim());
        if p.is_empty() {
            return true;
        }
        let n = fold(name);
        if p.iter().any(|&c| c == '*' || c == '?') {
            glob_match(&p, &n)
        } else {
            n.len() >= p.len() && n.windows(p.len()).any(|w| w == p.as_slice())
        }
    }

    #[test]
    fn star_dot_star_includes_names_without_an_extension() {
        let all = Matcher::new("*.*");
        assert!(all.is_match("README"));
        assert!(all.is_match("Отчёт"));
        assert!(!Matcher::new("*.txt").is_match("README"));
        let without_txt = Matcher::new("*.* -ext:txt");
        assert!(without_txt.is_match("README"));
        assert!(!without_txt.is_match("notes.txt"));
    }

    #[test]
    fn fast_ascii_path_matches_unicode_reference_across_all_scripts() {
        let patterns = [
            "",
            "   ",
            "\u{200C}",
            "r",
            "report",
            "REPORT",
            "quarterly-report-0999",
            "[draft]",
            "*.txt",
            "*report*.pdf",
            "report?.txt",
            "a*b*c",
            "*",
            "?",
            "???",
            "istanbul",
            "İSTANBUL",
            "sarki",
            "ÖĞRENCİ",
            "*cocuk*",
            "IŞIK",
            "ılık",
            "احمد",
            "أحمد",
            "تقرير 2026",
            "اح*.txt",
            "الكتاب",
            "مومن",
            "فاتوره",
            "میخواهم",
            "می\u{200C}خواهم",
            "می*م.txt",
            "کتابها",
            "report 2026",
            "cafe",
            "café",
            "ext:pdf",
            "-ext:lnk",
            "report ext:pdf,docx",
            "*.pdf ext:pdf",
            "sarki ext:mp3",
            "میخواهم ext:txt",
            "احمد ext:pdf,txt",
        ];
        let names = [
            "",
            "x",
            "abc",
            "aXXbYYc",
            "aXXbYY",
            "Report.TXT",
            "report2.txt",
            "invoice-quarterly-report-099900.pdf",
            "[DRAFT]_notes.docx",
            "{draft}_notes.docx",
            "Chrome.LNK",
            "İstanbul.txt",
            "Şarkı listesi.mp3",
            "ogrenci.xlsx",
            "Çocuk.jpg",
            "saray.txt",
            "isik.txt",
            "IŞIK.txt",
            "ILIK.txt",
            "أحمد.txt",
            "احمد.pdf",
            "تقرير ٢٠٢٦.txt",
            "ٱلْكِتَاب.pdf",
            "مؤمن.pdf",
            "فاتورة.pdf",
            "می\u{200C}خواهم.txt",
            "میخواهم.txt",
            "کتاب\u{200C}ها",
            "\u{200F}report\u{200E} 2026.pdf",
            "cafe\u{0301}.pdf",
        ];
        for pat in patterns {
            let m = Matcher::new(pat);
            for name in names {
                assert_eq!(
                    m.is_match(name),
                    reference_is_match(pat, name),
                    "mismatch for pattern={pat:?} name={name:?}",
                );
            }
        }
    }
}
