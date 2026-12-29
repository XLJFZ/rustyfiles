//! The equations of a Word or PowerPoint file (`m:oMath`) as text. On the page an equation is a drawing made of parts: a fraction is a
//! numerator and a denominator, with no "/" anywhere in the file. Read as bare letters, `(x+1)/2` is `x+12` and `c²` is `c2`, so every
//! kind of part is written the way Word writes it when it saves a document as plain text: `x=(-b±√(b²-4ac))/(2a)`.

use roxmltree::Node;

use crate::doc::{Level, Span, spans_text};

/// An equation (`oMath`), or a paragraph of them (`oMathPara`), as a line of plain text.
pub fn equation_text(equation: Node<'_, '_>) -> String {
    equation_spans(equation, &Span::default()).iter().map(|s| s.level.signs(&s.text)).collect()
}

/// The same as spans that look like `like`, with the raised and lowered parts marked as such.
pub(crate) fn equation_spans(equation: Node<'_, '_>, like: &Span) -> Vec<Span> {
    inside(equation, like)
}

fn is(n: Node<'_, '_>, name: &str) -> bool {
    n.tag_name().name() == name
}

/// The elements in `n` that show something: not its settings (`fPr`, `ctrlPr`), nor what was deleted while changes were tracked.
fn elements<'a, 'i>(n: Node<'a, 'i>) -> Vec<Node<'a, 'i>> {
    n.children().filter(|c| c.is_element() && !c.tag_name().name().ends_with("Pr") && !is(*c, "del") && !is(*c, "moveFrom")).collect()
}

/// A setting of a part (`<m:naryPr><m:chr m:val="∑"/>`): `None` when it is not there, "" when it is there without a value.
fn setting<'a>(n: Node<'a, '_>, name: &str) -> Option<&'a str> {
    let of = n.children().filter(|c| c.is_element() && c.tag_name().name().ends_with("Pr"));
    let found = of.flat_map(|p| p.children()).find(|c| is(*c, name))?;
    Some(found.attributes().find(|a| a.name() == "val").map_or("", |a| a.value()))
}

/// Whether a yes-or-no setting is on: there, and not switched off.
fn on(n: Node<'_, '_>, name: &str) -> bool {
    setting(n, name).is_some_and(|v| !matches!(v, "0" | "false" | "off"))
}

/// Whether the part itself, not what is in it, was deleted while changes were tracked.
fn deleted(n: Node<'_, '_>) -> bool {
    let of = n.children().filter(|c| c.is_element() && c.tag_name().name().ends_with("Pr"));
    of.flat_map(|p| p.children()).filter(|c| is(*c, "ctrlPr")).flat_map(|c| c.children()).any(|c| is(c, "del") || is(c, "moveFrom"))
}

/// The argument `name` of a part (the `num` of a fraction).
fn argument(n: Node<'_, '_>, name: &str, like: &Span) -> Vec<Span> {
    n.children().find(|c| is(*c, name)).map(|c| inside(c, like)).unwrap_or_default()
}

fn plain(text: impl Into<String>, like: &Span) -> Span {
    Span { text: text.into(), ..like.clone() }
}

/// Everything in `n`, one part after the other.
fn inside(n: Node<'_, '_>, like: &Span) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    let mut apart = false;
    for c in elements(n) {
        let spans = part_spans(c, like);
        let (Some(first), Some(last)) = (spans_text(&spans).chars().next(), spans.last()) else { continue };
        // On the page a fraction, a root or a function stands apart from the letter beside it. On one line `1/2` and `x` would become
        // `1/2x`, and `2` and `1/2` would become `21/2`: a space keeps them two things.
        let own = matches!(c.tag_name().name(), "f" | "rad" | "func" | "nary" | "sPre" | "groupChr");
        let written_out = matches!(c.tag_name().name(), "sSub" | "sSup" | "sSubSup" | "limLow" | "limUpp") && last.level == Level::Line;
        let ends_apart = (own || written_out) && !last.text.ends_with(['\'', '′', '″', '‴', '°', ' ']);
        // (each equation of a paragraph of them is a line)
        if is(c, "oMath") && out.last().is_some_and(|s| s.text != "\n") {
            out.push(Span::line_break());
        }
        let touches = |c: char| c.is_alphanumeric() || "([√∛∜".contains(c);
        let before = out.last().and_then(|s| s.text.chars().last());
        if touches(first) && (apart || own && before.is_some_and(|b| b.is_alphanumeric() || b == ')')) {
            out.push(plain(" ", like));
        }
        out.extend(spans);
        apart = ends_apart;
    }
    out
}

fn part_spans(n: Node<'_, '_>, like: &Span) -> Vec<Span> {
    let arg = |name: &str| argument(n, name, like);
    // (a raised or lowered part that Word was told to hide has only an empty box in it)
    let script = |name: &str, level: Level| if on(n, &format!("{name}Hide")) { Vec::new() } else { script(arg(name), level, like) };
    let mut out = Vec::new();
    match n.tag_name().name() {
        "r" => return run(n, like),
        // (a part deleted while changes were tracked: its line or sign is gone, and so are its letters, each marked as deleted itself)
        _ if deleted(n) => return inside(n, like),
        "f" => {
            // (a fraction without a line is two things one above the other: "n over k")
            let line = if setting(n, "type") == Some("noBar") { "¦" } else { "/" };
            out = grouped(arg("num"), like);
            out.push(plain(line, like));
            out.extend(grouped(arg("den"), like));
        }
        "sSub" | "sSup" | "sSubSup" => {
            out = base(arg("e"), like);
            out.extend(script("sub", Level::Below));
            out.extend(script("sup", Level::Above));
        }
        // (the numbers before the letter of an isotope)
        "sPre" => {
            out = script("sub", Level::Below);
            out.extend(script("sup", Level::Above));
            out.extend(arg("e"));
        }
        "limLow" | "limUpp" => {
            out = base(arg("e"), like);
            out.extend(self::script(arg("lim"), if is(n, "limLow") { Level::Below } else { Level::Above }, like));
        }
        "rad" => {
            let degree = if on(n, "degHide") { Vec::new() } else { arg("deg") };
            let sign = match spans_text(&degree).trim() {
                "" => "√",
                "3" => "∛",
                "4" => "∜",
                _ => {
                    out = self::script(degree, Level::Above, like);
                    "√"
                }
            };
            out.push(plain(sign, like));
            let e = arg("e");
            let text = spans_text(&e);
            let short = e.iter().all(|s| s.level == Level::Line) && (text.chars().count() == 1 || text.chars().all(char::is_numeric));
            out.extend(if short { e } else { bracketed(e, like) });
        }
        "nary" => {
            out.push(plain(setting(n, "chr").unwrap_or("∫"), like));
            out.extend(script("sub", Level::Below));
            out.extend(script("sup", Level::Above));
            if out.len() > 1 {
                out.push(plain(" ", like));
            }
            out.extend(arg("e"));
        }
        "func" => {
            out = arg("fName");
            let e = arg("e");
            let text = spans_text(&e);
            // (`sin` of a whole fraction, not the sine of its upper half)
            let e = if text.contains('/') && !whole(&e) { bracketed(e, like) } else { e };
            let close = text.starts_with(['(', '[', '{', '|', '‖']) && !spans_text(&out).ends_with(')');
            if !out.is_empty() && !close {
                out.push(plain(" ", like));
            }
            out.extend(e);
        }
        "d" => {
            out.push(plain(setting(n, "begChr").unwrap_or("("), like));
            out.extend(joined(n, "e", setting(n, "sepChr").unwrap_or("|"), like));
            out.push(plain(setting(n, "endChr").unwrap_or(")"), like));
        }
        // a matrix: its rows apart by ";", in brackets when it has none around it
        "m" => {
            let bare = !(alone(n) && n.parent().and_then(|e| e.parent()).is_some_and(|d| is(d, "d")));
            out.push(plain(if bare { "[" } else { "" }, like));
            for (i, row) in elements(n).into_iter().enumerate() {
                out.push(plain(if i > 0 { "; " } else { "" }, like));
                out.extend(joined(row, "e", ", ", like));
            }
            out.push(plain(if bare { "]" } else { "" }, like));
        }
        // equations one below the other: lines of their own, or apart by ";" inside something else (the cases of a function)
        "eqArr" => {
            let lines = alone(n) && n.parent().is_some_and(|p| is(p, "oMath"));
            for (i, e) in elements(n).into_iter().enumerate() {
                if i > 0 {
                    out.push(if lines { Span::line_break() } else { plain("; ", like) });
                }
                // (a "&" is not seen: the first is where the lines are aligned, the second is the room between two columns, and so on;
                // nor is the "#" before an equation's number)
                let mut marks = 0;
                for s in inside(e, like) {
                    let mut text = String::new();
                    for c in s.text.chars() {
                        marks += usize::from(c == '&');
                        match c {
                            '&' if marks % 2 == 0 => text.push(' '),
                            '&' => {}
                            '#' if on(n, "maxDist") => text.push(' '),
                            c => text.push(c),
                        }
                    }
                    out.push(Span { text, ..s });
                }
            }
        }
        "acc" => out = marked(arg("e"), setting(n, "chr").unwrap_or("\u{302}"), like),
        "bar" => out = marked(arg("e"), if setting(n, "pos") == Some("top") { "\u{305}" } else { "\u{332}" }, like),
        // (a brace over or under a part, or an arrow with words on it)
        "groupChr" => {
            out.push(plain(setting(n, "chr").unwrap_or("⏟"), like));
            out.extend(bracketed(arg("e"), like));
        }
        // (room kept for something that is not shown)
        "phant" if setting(n, "show").is_some() && !on(n, "show") => {}
        // a box, a content control, a tracked insertion: what is in it
        _ => return inside(n, like),
    }
    out.retain(|s| !s.text.is_empty());
    out
}

/// The text of a run.
fn run(n: Node<'_, '_>, like: &Span) -> Vec<Span> {
    // (text the writer hid: Word neither shows nor prints it)
    if on(n, "vanish") {
        return Vec::new();
    }
    let like = Span { bold: like.bold || matches!(setting(n, "sty"), Some("b" | "bi")), ..like.clone() };
    let hollow = setting(n, "scr") == Some("double-struck");
    let mut out = Vec::new();
    // (in an equation a tracked insertion is inside the run, around its text)
    let texts = elements(n).into_iter().flat_map(|c| if is(c, "ins") || is(c, "moveTo") { elements(c) } else { vec![c] });
    for c in texts {
        match c.tag_name().name() {
            // (without the signs that only say how two letters belong together and are never seen)
            "t" => {
                let seen = c.text().unwrap_or("").chars().filter(|c| !matches!(c, '\u{2061}'..='\u{2064}' | '\u{200b}'));
                let text: String = seen.map(|c| if hollow { hollow_letter(c) } else { c }).collect();
                if !text.is_empty() {
                    out.push(plain(text, &like));
                }
            }
            "tab" => out.push(plain(" ", &like)),
            "br" | "cr" => out.push(Span::line_break()),
            _ => {}
        }
    }
    out
}

/// The letters of the number sets (ℝ), which the file has as a plain letter and a setting.
fn hollow_letter(c: char) -> char {
    match c {
        'C' => 'ℂ',
        'H' => 'ℍ',
        'N' => 'ℕ',
        'P' => 'ℙ',
        'Q' => 'ℚ',
        'R' => 'ℝ',
        'Z' => 'ℤ',
        c => c,
    }
}

/// Whether `n` is all that its parent shows.
fn alone(n: Node<'_, '_>) -> bool {
    n.parent().is_some_and(|p| elements(p).len() == 1)
}

/// The arguments `name` of a part with `between` between them.
fn joined(n: Node<'_, '_>, name: &str, between: &str, like: &Span) -> Vec<Span> {
    let mut out = Vec::new();
    for (i, e) in elements(n).into_iter().filter(|e| is(*e, name)).enumerate() {
        if i > 0 {
            out.push(plain(between, like));
        }
        out.extend(inside(e, like));
    }
    out
}

/// A raised or lowered part. Where every character of it has a raised or lowered sign it is one in every format; else it is written
/// out as Word does, `e^(iπ)`: a text file has no small π, and `eiπ` is another number.
fn script(part: Vec<Span>, level: Level, like: &Span) -> Vec<Span> {
    let text = spans_text(&part).trim().to_string();
    let Some(first) = part.first() else { return Vec::new() };
    if level == Level::Above && text.chars().all(|c| "'′″‴".contains(c)) {
        return part;
    }
    if level == Level::Above && matches!(text.as_str(), "°" | "∘") {
        return vec![plain("°", like)];
    }
    // (there is no small comma: `x₁,₂` would be two things)
    if part.iter().all(|s| s.level == Level::Line) && !text.contains([',', '.']) && level.signs(&text) != text {
        return vec![Span { text, level, ..first.clone() }];
    }
    let mut out = vec![plain(if level == Level::Above { "^" } else { "_" }, like)];
    out.extend(if text.chars().count() == 1 && first.level == Level::Line { part } else { bracketed(part, like) });
    out
}

/// What a raised or lowered part belongs to: a fraction gets brackets (`(1/2)²`), the rest stands as on the page. (Some programs write
/// `(a+b)²` as a raised 2 on the last bracket alone.)
fn base(e: Vec<Span>, like: &Span) -> Vec<Span> {
    if spans_text(&e).contains('/') { grouped(e, like) } else { e }
}

/// A part with its brackets, if it needs them to stay one thing beside a "/".
fn grouped(part: Vec<Span>, like: &Span) -> Vec<Span> {
    if whole(&part) { part } else { bracketed(part, like) }
}

fn bracketed(part: Vec<Span>, like: &Span) -> Vec<Span> {
    if part.is_empty() || closed(&spans_text(&part)) {
        return part;
    }
    let mut out = vec![plain("(", like)];
    out.extend(part);
    out.push(plain(")", like));
    out
}

/// Whether a text is one pair of brackets and what is in them: `(a+b)`, not `(a)(b)`.
fn closed(text: &str) -> bool {
    let mut depth = 0;
    let one = text.char_indices().all(|(i, c)| {
        depth += i32::from(c == '(') - i32::from(c == ')');
        depth > 0 || i + 1 == text.len()
    });
    one && depth == 0 && text.starts_with('(')
}

/// Whether a part reads as one thing without brackets: a number, letters, either with raised or lowered parts, or a pair of brackets.
fn whole(part: &[Span]) -> bool {
    let line: String = part.iter().filter(|s| s.level == Level::Line).map(|s| s.text.as_str()).collect();
    // what is left without the parts written out after "^" and "_"
    let (mut bare, mut depth, mut after) = (String::new(), 0, false);
    for c in line.chars() {
        if depth > 0 || after {
            depth += i32::from(c == '(') - i32::from(c == ')');
            after = false;
        } else if c == '^' || c == '_' {
            after = true;
        } else if !matches!(c, '\'' | '′' | '″' | '‴' | '°' | '\u{300}'..='\u{36f}' | '\u{20d0}'..='\u{20ff}') {
            bare.push(c);
        }
    }
    bare.chars().all(|c| c.is_numeric() || c == '.' || c == ',') || bare.chars().all(|c| c.is_alphabetic() || c == '∞') || closed(&line)
}

/// A part with a mark over or under it: on the letter itself (`x̂`); a line on each of several letters; else after the part in brackets.
fn marked(e: Vec<Span>, mark: &str, like: &Span) -> Vec<Span> {
    let text = spans_text(&e);
    let letters = text.chars().filter(|c| c.is_alphanumeric()).count();
    let line = matches!(mark, "\u{305}" | "\u{332}");
    if letters == text.chars().count() && (letters == 1 || line) && e.iter().all(|s| s.level == Level::Line) {
        return e.into_iter().map(|s| Span { text: s.text.chars().flat_map(|c| [c.to_string(), mark.to_string()]).collect(), ..s }).collect();
    }
    let mut out = if letters > 1 { bracketed(e, like) } else { e };
    out.push(plain(mark, like));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text of an equation of the parts `x`. ([`r`]: a run; [`p`]: a part with its arguments; [`set`]: one with settings too)
    fn text(x: &str) -> String {
        let xml = format!("<m:oMath xmlns:m=\"m\" xmlns:w=\"w\">{x}</m:oMath>");
        equation_text(roxmltree::Document::parse(&xml).unwrap().root_element())
    }

    fn r(t: &str) -> String {
        format!("<m:r><m:t xml:space=\"preserve\">{t}</m:t></m:r>")
    }

    fn p(name: &str, args: &[(&str, &str)]) -> String {
        let args: String = args.iter().map(|(n, x)| if x.starts_with('<') { format!("<m:{n}>{x}</m:{n}>") } else { format!("<m:{n}>{}</m:{n}>", r(x)) }).collect();
        format!("<m:{name}>{args}</m:{name}>")
    }

    fn set(name: &str, settings: &str, args: &[(&str, &str)]) -> String {
        p(name, args).replacen('>', &format!("><m:{name}Pr>{settings}<m:ctrlPr/></m:{name}Pr>"), 1)
    }

    #[test]
    fn a_fraction_keeps_its_line_and_what_is_above_and_below_it() {
        let f = |a: &str, b: &str| p("f", &[("num", a), ("den", b)]);
        assert_eq!(text(&f("b", "c")), "b/c");
        assert_eq!(text(&f("x+1", "2a")), "(x+1)/(2a)");
        assert_eq!(text(&f(&f("a", "b"), "c")), "(a/b)/c");
        assert_eq!(text(&f(&p("d", &[("e", "a+b")]), "c")), "(a+b)/c", "it has its brackets already");
        assert_eq!(text(&f(&(p("d", &[("e", "a")]) + &p("d", &[("e", "b")])), "c")), "((a)(b))/c");
        assert_eq!(text(&f(&p("sSup", &[("e", "x"), ("sup", "a+b")]), "y")), "x^(a+b)/y");
        // beside other things: neither 21/2 nor 1/2x
        assert_eq!(text(&(r("2") + &f("1", "2") + &r("x"))), "2 1/2 x");
        assert_eq!(text(&(r("a=") + &f("b", "c") + &r("+d"))), "a=b/c+d");
        assert_eq!(text(&p("d", &[("e", &set("f", "<m:type m:val=\"noBar\"/>", &[("num", "n"), ("den", "k")]))])), "(n¦k)");
    }

    #[test]
    fn raised_and_lowered_parts_do_not_run_into_the_letter() {
        let sup = |a: &str, b: &str| p("sSup", &[("e", a), ("sup", b)]);
        assert_eq!(text(&(r("E=m") + &sup("c", "2"))), "E=mc²");
        assert_eq!(text(&(sup("e", "iπ") + &r("+1"))), "e^(iπ)+1", "there is no small π");
        assert_eq!(text(&(sup("2", "a") + &r("b"))), "2^a b");
        assert_eq!(text(&sup("x", &sup("y", "2"))), "x^(y²)");
        assert_eq!(text(&(sup("f", "'") + &p("d", &[("e", "x")]))), "f'(x)");
        assert_eq!(text(&sup("90", "∘")), "90°");
        assert_eq!(text(&sup(&p("f", &[("num", "1"), ("den", "2")]), "n")), "(1/2)ⁿ");
        assert_eq!(text(&(r("(a+b") + &sup(")", "2"))), "(a+b)²", "the 2 on the last bracket alone");
        assert_eq!(text(&p("sSubSup", &[("e", "x"), ("sub", "1"), ("sup", "2")])), "x₁²");
        assert_eq!(text(&p("sSub", &[("e", "a"), ("sub", "1,2")])), "a_(1,2)");
        assert_eq!(text(&(r("2") + &p("sPre", &[("sub", "6"), ("sup", "14"), ("e", "C")]))), "2 ₆¹⁴C");
    }

    #[test]
    fn roots_sums_and_functions_are_written_out() {
        let root = |s: &str, d: &str, e: &str| set("rad", s, &[("deg", d), ("e", e)]);
        assert_eq!(text(&(root("<m:degHide m:val=\"1\"/>", "", "2") + &r("π"))), "√2 π");
        assert_eq!(text(&root("", "3", "x+1")), "∛(x+1)");
        assert_eq!(text(&(r("2") + &root("<m:degHide m:val=\"0\"/>", "n", "ab"))), "2 ⁿ√(ab)");
        assert_eq!(text(&set("nary", "<m:chr m:val=\"∑\"/>", &[("sub", "i=1"), ("sup", "n"), ("e", "i")])), "∑ᵢ₌₁ⁿ i");
        assert_eq!(text(&(set("nary", "<m:supHide/>", &[("sub", "D"), ("sup", ""), ("e", "f")]) + &r("dA"))), "∫_D f dA");
        assert_eq!(text(&p("nary", &[("sub", ""), ("sup", ""), ("e", "f(x)dx")])), "∫f(x)dx");
        let func = |n: &str, e: &str| p("func", &[("fName", n), ("e", e)]);
        assert_eq!(text(&(r("x") + &func("sin", "θ") + &func("cos", "θ"))), "x sin θ cos θ");
        assert_eq!(text(&func("sin", &p("d", &[("e", "x+y")]))), "sin(x+y)");
        assert_eq!(text(&func(&p("limLow", &[("e", "lim"), ("lim", "n→∞")]), &p("f", &[("num", "1"), ("den", "n")]))), "lim_(n→∞) (1/n)");
    }

    #[test]
    fn brackets_rows_and_marks_are_kept() {
        let d = |s: &str, args: &[(&str, &str)]| set("d", s, args);
        assert_eq!(text(&d("<m:begChr m:val=\"[\"/><m:endChr m:val=\")\"/>", &[("e", "a,b")])), "[a,b)");
        assert_eq!(text(&d("", &[("e", "a"), ("e", "b")])), "(a|b)");
        let row = |a: &str, b: &str| p("mr", &[("e", a), ("e", b)]);
        let matrix = format!("<m:m><m:mPr/>{}{}</m:m>", row("1", "2"), row("3", "4"));
        assert_eq!(text(&matrix), "[1, 2; 3, 4]");
        assert_eq!(text(&d("", &[("e", &matrix)])), "(1, 2; 3, 4)");
        let cases = p("eqArr", &[("e", "x&amp;, x≥0"), ("e", "-x&amp;, x&lt;0")]);
        assert_eq!(text(&(r("|x|=") + &d("<m:begChr m:val=\"{\"/><m:endChr m:val=\"\"/>", &[("e", &cases)]))), "|x|={x, x≥0; -x, x<0");
        assert_eq!(text(&p("eqArr", &[("e", "a&amp;=b&amp;&amp;c"), ("e", "&amp;=d")])), "a=b c\n=d");
        assert_eq!(text(&set("eqArr", "<m:maxDist m:val=\"1\"/>", &[("e", "a=b#(1)")])), "a=b (1)");
        assert_eq!(text(&p("acc", &[("e", "x")])), "x\u{302}");
        assert_eq!(text(&set("acc", "<m:chr m:val=\"\u{20d7}\"/>", &[("e", "AB")])), "(AB)\u{20d7}");
        assert_eq!(text(&set("bar", "<m:pos m:val=\"top\"/>", &[("e", "AB")])), "A\u{305}B\u{305}");
        assert_eq!(text(&(r("A") + &set("groupChr", "<m:chr m:val=\"→\"/>", &[("e", "k")]) + &r("B"))), "A→(k) B");
    }

    #[test]
    fn an_equation_shows_what_word_shows() {
        let del = format!("<w:del>{}</w:del><w:ins>{}</w:ins>", r("old"), r("new"));
        assert_eq!(text(&del), "new");
        // (as Word writes them)
        let tracked = |mark: &str| {
            let run = |t: &str| format!("<m:r><w:{mark}><w:rPr/><m:t>{t}</m:t></w:{mark}></m:r>");
            format!("<m:f><m:fPr><m:ctrlPr><w:{mark}><w:rPr/></w:{mark}></m:ctrlPr></m:fPr><m:num>{}</m:num><m:den>{}</m:den></m:f>", run("a"), run("b"))
        };
        assert_eq!(text(&tracked("ins")), "a/b");
        assert_eq!(text(&tracked("del")), "");
        assert_eq!(text("<m:r><w:rPr><w:vanish/></w:rPr><m:t>x</m:t></m:r><m:r><m:t>y</m:t></m:r>"), "y");
        assert_eq!(text(&(set("phant", "<m:show m:val=\"0\"/>", &[("e", "x")]) + &set("phant", "", &[("e", "y")]))), "y");
        assert_eq!(text("<m:r><m:rPr><m:scr m:val=\"double-struck\"/></m:rPr><m:t>R</m:t></m:r>"), "ℝ");
        assert_eq!(text(&r("f\u{2061}x")), "fx", "a sign that is never seen");
        assert_eq!(text(&format!("<m:box><m:boxPr/><m:e><w:sdt><w:sdtPr><w:id/></w:sdtPr><w:sdtContent>{}</w:sdtContent></w:sdt></m:e></m:box>", r("x"))), "x");
        assert_eq!(text(""), "");
    }

    #[test]
    fn an_equation_of_endless_parts_is_read() {
        let deep = format!("{}{}{}", "<m:f><m:num>".repeat(300), r("x"), "</m:num><m:den><m:r><m:t>2</m:t></m:r></m:den></m:f>".repeat(300));
        assert!(text(&deep).ends_with("/2)/2"));
    }
}
