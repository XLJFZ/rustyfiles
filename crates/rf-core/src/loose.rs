//! Names that are not what was typed, but nearly: "projrep" for `project-report.md`, "hanbook" for `handbook.pdf`, "项报告" for
//! `项目报告.docx` (discussions 2974 and 3172). HyperSearch asks this only for the rows its ordinary matching leaves empty.
//!
//! Three ways to be near, best first. In all of them the first letter is right and stands at the start of a word of the name:
//! without that, a few letters are near something in every long file name.
//! 1. The beginnings of words, in their order: proj|rep, win|tools.
//! 2. One letter wrong, missing, too many or swapped with the next; two from 8 letters on.
//! 3. Letters left out, as long as what is left covers half of the text it stands for: "prjrep".
//!
//! WHY the letters' set first ([`Loose::rank`]): this runs over every different name of a drive, half a million of them, at a
//! keystroke. Whether a name holds the letters at all costs a pass over its bytes and leaves few names for the rest.

use crate::entry::fold_search;

/// A text shorter than this is near too many names. A letter of a script that writes a word in one or two counts double.
const MIN_LETTERS: usize = 5;
/// Word beginnings say more than letters: "proj" + "re" is enough from this many on.
const MIN_PIECED: usize = 4;
/// Longer than this nobody types to find a file; the tables below stay small.
const MAX_LETTERS: usize = 40;
/// A word's beginning counts from two letters: single ones would be initials, which match too much by chance in file names.
const PIECE: usize = 2;
const MAX_PIECES: usize = 4;
/// From this [`Loose::rank`] on the name holds the typed text but for a letter or two, or the beginnings of its words. Below it the letters
/// only come in that order, which a long name often does by chance: "raport" is in "Mixed Reality Portal".
pub const CLOSE: i32 = 60;

/// A bit per letter: a-z, 0-9, and the other letters spread over the bits left. 0: a separator.
fn bit(c: char) -> u64 {
    match c {
        'a'..='z' => 1 << (c as u32 - 'a' as u32),
        '0'..='9' => 1 << (26 + c as u32 - '0' as u32),
        c if c.is_alphanumeric() => 1 << (36 + c as u32 % 28),
        _ => 0,
    }
}

/// [`bit`] for the bytes of a plain ASCII name, either case.
static ASCII: std::sync::LazyLock<[u64; 128]> = std::sync::LazyLock::new(|| std::array::from_fn(|b| bit((b as u8).to_ascii_lowercase() as char)));

/// A typed text, ready to be compared with many names.
pub struct Loose {
    letters: Vec<char>,
    set: u64,
    /// How many letters may be wrong (rule 2); 0: the rule is off for this text.
    typos: usize,
    /// Rule 3 is on.
    gaps: bool,
}

impl Loose {
    /// `None` for a text too short (or absurdly long) to be compared this way.
    pub fn new(query: &str) -> Option<Loose> {
        let letters: Vec<char> = fold_search(query).chars().filter(|c| c.is_alphanumeric()).collect();
        let n = letters.len();
        // (from U+2E80 on: Chinese, Japanese, Korean)
        let weight = n + letters.iter().filter(|c| **c >= '\u{2E80}').count();
        if weight < MIN_PIECED || n > MAX_LETTERS {
            return None;
        }
        Some(Loose {
            set: letters.iter().fold(0, |s, c| s | bit(*c)),
            typos: match n {
                0..MIN_LETTERS => 0,
                5..=7 => 1,
                _ => 2,
            },
            gaps: weight >= MIN_LETTERS,
            letters,
        })
    }

    /// How near `name` is, 1 to 100; `None`: not near.
    pub fn rank(&self, name: &str) -> Option<i32> {
        // (a letter the name does not have at all is a typo, and so is each other one)
        let missing = |set: u64| (self.set & !set).count_ones() as usize;
        let text = if name.is_ascii() {
            let table = &*ASCII;
            let set = name.bytes().fold(0, |s, b| s | table[b as usize]);
            if missing(set) > self.typos {
                return None;
            }
            Text::ascii(name)
        } else {
            let folded = fold_search(name);
            if missing(folded.chars().fold(0, |s, c| s | bit(c))) > self.typos {
                return None;
            }
            Text::folded(&folded)
        };
        let near = [self.pieces(&text), self.typo(&text), self.gaps(&text)].into_iter().flatten().max()?;
        // among equals the shorter name: more of it was typed
        Some(near + (40 - text.letters.len() as i32).max(0) / 8)
    }

    /// Rule 1: the text cut into beginnings of words of the name, in the name's order.
    fn pieces(&self, t: &Text) -> Option<i32> {
        let (q, n) = (&self.letters, self.letters.len());
        // for every number of letters placed so far, the earliest place in the name where the last piece ends
        let mut ends = vec![usize::MAX; n + 1];
        ends[0] = 0;
        for count in 1..=MAX_PIECES {
            let mut next = vec![usize::MAX; n + 1];
            for (i, &from) in ends.iter().enumerate().filter(|(_, e)| **e != usize::MAX) {
                for &s in t.starts.iter().filter(|s| **s >= from) {
                    let same = q[i..].iter().zip(&t.letters[s..]).take_while(|(a, b)| a == b).count();
                    for len in PIECE..=same {
                        next[i + len] = next[i + len].min(s + len);
                    }
                }
            }
            if next[n] != usize::MAX {
                return Some(95 - 10 * count as i32 + self.at_start(t));
            }
            ends = next;
        }
        None
    }

    /// Rule 2: the distance (letters wrong, missing, too many, swapped) from the text to what a word of the name starts.
    fn typo(&self, t: &Text) -> Option<i32> {
        if self.typos == 0 {
            return None;
        }
        let q = &self.letters;
        let mut best = self.typos + 1;
        for &s in t.starts.iter().filter(|s| t.letters[**s] == q[0]) {
            let part = &t.letters[s..t.letters.len().min(s + q.len() + self.typos)];
            // rows over the text, columns over the name's part (optimal string alignment)
            let w = part.len() + 1;
            let mut two = vec![0; w];
            let mut one: Vec<usize> = (0..w).collect();
            for i in 1..=q.len() {
                let mut row = vec![i; w];
                for j in 1..w {
                    row[j] = (one[j] + 1).min(row[j - 1] + 1).min(one[j - 1] + usize::from(q[i - 1] != part[j - 1]));
                    if i > 1 && j > 1 && q[i - 1] == part[j - 2] && q[i - 2] == part[j - 1] {
                        row[j] = row[j].min(two[j - 2] + 1);
                    }
                }
                if row.iter().all(|&d| d >= best) {
                    one = row;
                    break;
                }
                two = one;
                one = row;
            }
            // (the name may go on after it: any end will do)
            best = best.min(one.into_iter().min().unwrap_or(best));
        }
        (best <= self.typos).then(|| 90 - 15 * best as i32 + self.at_start(t))
    }

    /// Rule 3: all letters in order from a word's start, over at most twice their number.
    fn gaps(&self, t: &Text) -> Option<i32> {
        let q = &self.letters;
        if !self.gaps {
            return None;
        }
        let span = t.starts.iter().filter(|s| t.letters[**s] == q[0]).filter_map(|&s| {
            let mut left = q.iter().peekable();
            for (i, c) in t.letters[s..].iter().take(2 * q.len()).enumerate() {
                left.next_if(|l| *l == c);
                if left.peek().is_none() {
                    return Some(i + 1);
                }
            }
            None
        });
        span.min().map(|s| 50 - (s - q.len()) as i32 + self.at_start(t))
    }

    fn at_start(&self, t: &Text) -> i32 {
        if t.letters.first() == self.letters.first() { 5 } else { 0 }
    }
}

/// A name as its letters (folded, separators left out) and where its words start among them.
struct Text {
    letters: Vec<char>,
    starts: Vec<usize>,
}

impl Text {
    /// The words of `ProjectReport` too: a capital after a small letter starts one, and so does a number after letters.
    fn ascii(name: &str) -> Text {
        let mut t = Text { letters: Vec::with_capacity(name.len()), starts: Vec::new() };
        let mut before = b' ';
        for b in name.bytes() {
            if b.is_ascii_alphanumeric() {
                if !before.is_ascii_alphanumeric() || (b.is_ascii_uppercase() && before.is_ascii_lowercase()) || (b.is_ascii_digit() && before.is_ascii_alphabetic()) {
                    t.starts.push(t.letters.len());
                }
                t.letters.push(b.to_ascii_lowercase() as char);
            }
            before = b;
        }
        t
    }

    fn folded(name: &str) -> Text {
        let mut t = Text { letters: Vec::new(), starts: Vec::new() };
        let mut inside = false;
        for c in name.chars() {
            if c.is_alphanumeric() {
                if !inside {
                    t.starts.push(t.letters.len());
                }
                t.letters.push(c);
            }
            inside = c.is_alphanumeric();
        }
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rank(q: &str, name: &str) -> Option<i32> {
        Loose::new(q)?.rank(name)
    }

    #[test]
    fn beginnings_of_words_find_the_name() {
        for (q, name) in [
            ("projrep", "project-report.md"),
            ("ProjRep", "Project Report 2026.docx"),
            ("projrep", "ProjectReport.docx"),
            ("wintools", "win_tools"),
            ("win tool", "win_tools"),
            ("invjan26", "invoice january 26.pdf"),
            ("umonaj", "Umowa najmu.pdf"),
        ] {
            assert!(rank(q, name).is_some(), "{q} → {name}");
        }
        // in the name's order, and not from single letters
        assert_eq!(rank("reproj", "project-report.md"), None);
        assert_eq!(rank("prjt", "project-report.md"), None);
    }

    #[test]
    fn a_letter_missing_wrong_swapped_or_too_many_finds_the_name() {
        // (one missing, three times; then swapped, wrong, too many: discussion 3172)
        for q in ["hanbook", "hndbook", "handbok", "hadnbook", "hansbook", "handdbook"] {
            assert!(rank(q, "handbook.pdf").is_some(), "{q}");
        }
        assert!(rank("raprot", "Raport roczny.xlsx").is_some());
        assert!(rank("fakturra", "2026 Faktura.pdf").is_some(), "a later word");
        assert!(rank("screnshto", "Screenshot 12.png").is_some(), "two from 8 letters on");
        assert_eq!(rank("hondbik", "handbook.pdf"), None, "two in a short one are another word");
    }

    #[test]
    fn letters_left_out_find_the_name() {
        assert!(rank("prjrep", "project-report.md").is_some());
        assert!(rank("prjct", "project.md").is_some());
        // (discussion 2974)
        assert!(rank("项报告", "项目报告.docx").is_some());
        assert_eq!(rank("项告", "项目报告.docx"), None, "two are too few");
        assert_eq!(rank("pjtre", "p-long-jungle-of-names-that-trail-on.re"), None, "scattered over the name by chance");
    }

    #[test]
    fn short_texts_and_other_names_are_not_near() {
        assert!(Loose::new("abc").is_none() && Loose::new(" - ").is_none() && Loose::new(&"a".repeat(41)).is_none());
        assert_eq!(rank("dock", "lock.txt"), None);
        assert_eq!(rank("dock", "duck.txt"), None);
        assert_eq!(rank("notes", "votes.txt"), None, "the first letter is right");
        assert_eq!(rank("report", "Holiday pictures"), None);
        assert_eq!(rank("report", ""), None);
        assert_eq!(rank("report", "...."), None);
    }

    #[test]
    fn letters_with_marks_are_read_as_plain_ones() {
        assert!(rank("sarklistesi", "Şarkı listesi.txt").is_some());
        assert!(rank("ozgecms", "Özgeçmiş.docx").is_some());
    }

    #[test]
    fn letters_that_only_come_in_order_are_not_close() {
        for (q, n) in [("raport", "Mixed Reality Portal"), ("reprot", "Repeater Host"), ("prjct", "project")] {
            assert!(rank(q, n).unwrap() < CLOSE, "{q} {n}");
        }
        for (q, n) in [("raport", "Reports"), ("reprot", "old project reports of the year 2026, all of them.txt"), ("notpad", "Notepad"), ("screnshto", "Screenshot 12.png"), ("projrep", "project-report.md")] {
            assert!(rank(q, n).unwrap() >= CLOSE, "{q} {n}");
        }
    }

    #[test]
    fn the_nearer_name_ranks_higher() {
        let order = |q: &str, names: &[&str]| {
            let r: Vec<i32> = names.iter().map(|n| rank(q, n).unwrap_or_else(|| panic!("{q} → {n}"))).collect();
            assert!(r.windows(2).all(|w| w[0] > w[1]), "{q}: {names:?} {r:?}");
        };
        // two words, the same later in the name, letters left out
        order("projrep", &["project-report.md", "old project-report.md", "pxrxoxjxrxexp.md"]);
        // one wrong before two
        order("screenshto", &["screenshot.png", "screnshot.png"]);
        for (q, n) in [("projrep", "project-report.md"), ("hanbook", "handbook.pdf"), ("prjrep", "p-r-j-r-e-p")] {
            assert!((1..=100).contains(&rank(q, n).unwrap()));
        }
    }
}
