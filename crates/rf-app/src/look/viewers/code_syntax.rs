//! Which grammar colours a file of code. syntect brings some seventy grammars, but none for TypeScript, TOML, SCSS, PowerShell and
//! other types met every day, whose text stayed in one colour. Those get a small grammar of our own here: comments, strings, numbers,
//! the language's words, types and calls. It does not know the language's structure, so it never colours more than one line wrong
//! (a string ends at its line's end, unless the language has strings over several lines).

use std::path::Path;
use std::sync::OnceLock;

use syntect::parsing::{SyntaxDefinition, SyntaxReference, SyntaxSet, SyntaxSetBuilder};

/// Types that one of syntect's grammars fits, though it does not name them.
const SAME_AS: &[(&str, &str)] = &[
    ("mjs", "js"), ("cjs", "js"), ("jsonc", "json"), ("json5", "js"), ("ipynb", "json"), ("webmanifest", "json"),
    ("csproj", "xml"), ("vbproj", "xml"), ("vcxproj", "xml"), ("fsproj", "xml"), ("props", "xml"), ("targets", "xml"), ("xaml", "xml"),
    ("plist", "xml"), ("resx", "xml"), ("nuspec", "xml"), ("vue", "html"), ("svelte", "html"),
];

/// A family of languages that write comments and strings alike.
#[derive(Clone, Copy, PartialEq)]
enum Family {
    /// `//` and `/* */`, strings in double or single quotes.
    C,
    /// As C, with strings between backticks that run over lines.
    Script,
    /// As C, with `$names`, `@rules`, colours and units.
    Css,
    /// `#` starts a comment.
    Hash,
    /// PowerShell: `#` and `<# #>`, `$names`, `-operators`; its words in any case.
    PowerShell,
    /// `#` or `;` starts a comment, `[section]`, `name = value`.
    Ini,
    /// `'` starts a comment; words in any case.
    Basic,
}

/// Our own grammars: the name, its extensions, its family and its words.
const OWN: &[(&str, &str, Family, &str)] = &[
    ("TypeScript", "ts tsx mts cts jsx", Family::Script, "abstract any as asserts async await bigint boolean break case catch class const constructor continue debugger declare default delete do else enum export extends finally for from function get if implements import in infer instanceof interface is keyof let namespace never new number object of override private protected public readonly return satisfies set static string super switch symbol this throw try type typeof unique unknown var void while with yield"),
    ("Kotlin", "kt kts", Family::C, "abstract actual annotation as break by catch class companion const constructor continue data do else enum expect external final finally for fun get if import in infix init inline inner interface internal is lateinit object open operator out override package private protected public reified return sealed set super suspend tailrec this throw try typealias val var vararg when where while"),
    ("Swift", "swift", Family::C, "actor any as associatedtype async await break case catch class continue convenience default defer deinit do else enum extension fallthrough fileprivate final for func get guard if import in indirect init inout internal is lazy let mutating nonisolated open operator override private protocol public repeat required rethrows return self set some static struct subscript super switch throw throws try typealias unowned var weak where while"),
    ("Dart", "dart", Family::C, "abstract as assert async await base break case catch class const continue covariant default deferred do dynamic else enum export extends extension external factory final finally for get if implements import in interface is late library mixin new on operator part required rethrow return sealed set show static super switch sync this throw try typedef var void when while with yield"),
    ("Zig", "zig", Family::C, "align allowzero and anyframe anytype asm async await break callconv catch comptime const continue defer else enum errdefer error export extern fn for if inline noalias nosuspend opaque or orelse packed pub resume return struct suspend switch test threadlocal try union unreachable usingnamespace var volatile while"),
    ("Shader", "hlsl glsl wgsl vert frag comp fx fxh", Family::C, "attribute bool break buffer case cbuffer const continue default discard do else false float float2 float3 float4 float4x4 fn for half highp if in inout int layout let lowp mat2 mat3 mat4 mediump out precision register return sampler sampler2D shared static struct switch uint uniform var varying vec2 vec3 vec4 void while"),
    ("CSS with nesting", "scss less", Family::Css, "important default and or not from through to if else"),
    ("TOML", "toml lock", Family::Ini, ""),
    ("INI", "ini cfg conf inf reg editorconfig gitconfig env", Family::Ini, ""),
    ("PowerShell", "ps1 psm1 psd1", Family::PowerShell, "begin break catch class continue data do dynamicparam else elseif end enum exit filter finally for foreach from function hidden if in param process return static switch throw trap try until using while"),
    ("CMake", "cmake", Family::Hash, "AND CACHE COMMAND DEFINED ELSE ELSEIF ENDFOREACH ENDFUNCTION ENDIF ENDMACRO EQUAL EXISTS FOREACH FUNCTION IF INTERFACE MACRO MATCHES NOT OR PRIVATE PUBLIC REQUIRED STREQUAL VERSION else elseif endforeach endfunction endif endmacro foreach function if macro while"),
    ("Dockerfile", "dockerfile", Family::Hash, "ADD ARG AS CMD COPY ENTRYPOINT ENV EXPOSE FROM HEALTHCHECK LABEL ONBUILD RUN SHELL STOPSIGNAL USER VOLUME WORKDIR"),
    ("Nim", "nim", Family::Hash, "and as asm block break case cast concept const continue converter defer discard distinct div do elif else end enum except export finally for from func if import in include interface is isnot iterator let macro method mixin mod nil not notin object of or out proc ptr raise ref return shl shr static template try tuple type using var when while xor yield"),
    ("Elixir", "ex exs", Family::Hash, "after alias and case catch cond def defdelegate defguard defimpl defmacro defmodule defp defprotocol defstruct do else end fn for if import in not or quote raise receive require rescue super try unless unquote use when with"),
    ("Awk", "awk", Family::Hash, "BEGIN END break continue delete do else exit for function getline if in next print printf return while"),
    ("Visual Basic", "vb vbs bas", Family::Basic, "And As Boolean ByRef ByVal Call Case Catch Class Const Dim Do Each Else ElseIf End Enum Error Exit Explicit Finally For Function Get If Implements Imports In Inherits Integer Is Loop Me Mod Module Namespace New Next Not Nothing Object On Option Or Private Property Protected Public ReDim Resume Return Select Set Shared String Sub Then To Try Until Wend While With"),
];

/// The grammar of one of [`OWN`], as the text syntect reads.
fn grammar(name: &str, family: Family, words: &str) -> String {
    let mut rules: Vec<(&str, &str)> = Vec::new();
    let mut spans: Vec<(&str, &str, &str)> = Vec::new();
    match family {
        Family::C | Family::Script | Family::Css => {
            rules.push((r"(?<!:)//.*$", "comment.line"));
            spans.push((r"/\*", r"\*/", "comment.block"));
        }
        Family::PowerShell => {
            spans.push(("<#", "#>", "comment.block"));
            rules.push(("#.*$", "comment.line"));
        }
        // (`#` in the middle of a word is no comment: a colour, a link)
        Family::Hash => rules.push((r"(?<!\S)#.*$", "comment.line")),
        Family::Ini => rules.push((r"(^|(?<=\s))[#;].*$", "comment.line")),
        Family::Basic => rules.push(("'.*$", "comment.line")),
    }
    spans.push(("\"", "\"|$", "string.quoted.double"));
    if family == Family::Script {
        spans.push(("`", "`", "string.quoted.other"));
    }
    if !matches!(family, Family::Basic | Family::Ini) {
        spans.push(("'", "'|$", "string.quoted.single"));
    }
    if family == Family::Ini {
        // (a value in single quotes, as TOML has them; not an apostrophe in a value that is plain words)
        rules.push((r"(?<=[=,\[]|[=,\[]\s)'[^']*'", "string.quoted.single"));
        rules.push((r"^\s*\[.*?\]+", "entity.name.function"));
        rules.push((r#"^\s*[^=:\s"'\[][^=:]*?(?=\s*[=:])"#, "entity.name.tag"));
    }
    if family == Family::Css {
        rules.push((r"@[\w-]+", "keyword.control"));
        rules.push((r"#[0-9a-fA-F]{3,8}\b(?=[^{]*(;|$))", "constant.numeric"));
        rules.push((r"[\w-]+(?=\s*:[^:{]*(;|$))", "support.type.property-name"));
        rules.push((r"[.#&][\w-]+", "entity.name.class"));
        rules.push((r"\b\d+(\.\d+)?(px|r?em|%|vh|vw|s|ms|deg|fr|pt)?", "constant.numeric"));
    }
    if matches!(family, Family::PowerShell | Family::Css) {
        rules.push((r"\$[\w:-]+", "variable.other"));
    }
    if family == Family::PowerShell {
        rules.push((r"(?<=\s)-(?i:eq|ne|gt|lt|ge|le|like|match|and|or|not|in|contains|replace|split|join|is|as)\b", "keyword.operator"));
        rules.push((r"\b[A-Z]\w+-[A-Z]\w+\b", "support.function"));
    }
    let any_case = if matches!(family, Family::PowerShell | Family::Basic) { "(?i)" } else { "" };
    let words = format!(r"{any_case}\b({})\b", words.split_whitespace().collect::<Vec<_>>().join("|"));
    if words.len() > any_case.len() + 6 {
        rules.push((&words, "keyword.control"));
    }
    rules.push((r"(?i)\b(true|false|null|nil|undefined|NaN|on|off|yes|no)\b(?!\s*[=:(])", "constant.language"));
    rules.push((r"\b(0[xX][0-9a-fA-F_]+|0[bB][01_]+|\d[\d_]*(\.\d[\d_]*)?([eE][+-]?\d+)?)\b", "constant.numeric"));
    if !matches!(family, Family::Ini | Family::Css) {
        rules.push((r"\b[A-Za-z_]\w*(?=\s*\()", "entity.name.function"));
        rules.push((r"\b[A-Z][a-z]\w*\b", "support.class"));
    }
    let quoted = |s: &str| format!("'{}'", s.replace('\'', "''"));
    let mut out = format!("%YAML 1.2\n---\nname: {name}\nscope: source.own\ncontexts:\n  main:\n");
    for (start, end, scope) in &spans {
        out += &format!("    - match: {}\n      push:\n        - meta_scope: {scope}\n", quoted(start));
        // (a path in PowerShell, Visual Basic or a settings file has backslashes that escape nothing)
        if scope.starts_with("string") && !matches!(family, Family::PowerShell | Family::Basic) {
            out += "        - match: '\\\\.'\n          scope: constant.character.escape\n";
        }
        out += &format!("        - match: {}\n          pop: true\n", quoted(end));
    }
    for (find, scope) in &rules {
        out += &format!("    - match: {}\n      scope: {scope}\n", quoted(find));
    }
    out
}

/// The grammar of ours for an extension, made at the first file of its language (all of them together take some 70 ms).
fn own(ext: &str) -> Option<&'static SyntaxSet> {
    static SETS: [OnceLock<SyntaxSet>; OWN.len()] = [const { OnceLock::new() }; OWN.len()];
    let i = OWN.iter().position(|(_, exts, ..)| exts.split(' ').any(|e| e == ext))?;
    let (name, _, family, words) = OWN[i];
    Some(SETS[i].get_or_init(|| {
        let mut set = SyntaxSetBuilder::new();
        match SyntaxDefinition::load_from_str(&grammar(name, family, words), true, Some(name)) {
            Ok(def) => set.add(def),
            Err(e) => log::error!("look: the {name} grammar does not load: {e}"),
        }
        set.build()
    }))
}

/// syntect's own grammars, read once.
fn bundled() -> &'static SyntaxSet {
    static SET: OnceLock<SyntaxSet> = OnceLock::new();
    SET.get_or_init(SyntaxSet::load_defaults_newlines)
}

/// The grammar for a file: by its extension, by its whole name (`Dockerfile`, `Makefile`), or by its first line (`#!/bin/sh`). `None`
/// for plain text, which has nothing to colour.
pub(crate) fn find(path: &Path, first_line: &str) -> Option<(&'static SyntaxSet, &'static SyntaxReference)> {
    let part = |s: Option<&std::ffi::OsStr>| s.and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
    let ext = part(path.extension());
    let name = part(path.file_name());
    let ext = SAME_AS.iter().find(|(e, _)| *e == ext).map_or(ext.as_str(), |(_, same)| same);
    let by = |word: &str| match own(word) {
        Some(set) => set.syntaxes().first().map(|s| (set, s)),
        None => bundled().find_syntax_by_extension(word).map(|s| (bundled(), s)),
    };
    // (syntect names Makefile and the like with a capital)
    let found = by(ext).or_else(|| by(name.trim_start_matches('.'))).or_else(|| path.file_name().and_then(|n| n.to_str()).and_then(by));
    let found = found.or_else(|| bundled().find_syntax_by_first_line(first_line).map(|s| (bundled(), s)))?;
    (found.1.name != "Plain Text").then_some(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::viewers::text::{EXTENSIONS, syntax_highlight};

    fn name_of(file: &str) -> Option<&'static str> {
        find(Path::new(file), "").map(|(_, s)| s.name.as_str())
    }

    #[test]
    fn every_grammar_of_our_own_loads_and_no_type_is_listed_twice() {
        let mut seen = std::collections::HashSet::new();
        for (name, exts, ..) in OWN {
            for ext in exts.split(' ') {
                assert!(seen.insert(ext), "{ext} twice");
                assert_eq!(name_of(&format!("a.{ext}")), Some(*name), "{ext}");
            }
        }
        for (ext, same) in SAME_AS {
            assert!(seen.insert(ext), "{ext} twice");
            assert!(bundled().find_syntax_by_extension(same).is_some(), "{same}");
        }
    }

    #[test]
    fn a_file_is_known_by_its_whole_name_and_by_its_first_line() {
        assert_eq!(name_of("Dockerfile"), Some("Dockerfile"));
        assert_eq!(name_of("Makefile"), Some("Makefile"));
        assert_eq!(name_of(".editorconfig"), Some("INI"));
        assert_eq!(name_of("A.TS"), Some("TypeScript"));
        assert_eq!(name_of("notes.txt"), None);
        assert!(find(Path::new("run"), "#!/bin/bash").is_some());
    }

    #[test]
    fn the_code_types_directlook_opens_have_colours() {
        // plain by nature, or a language nobody asked for yet
        let plain = ["txt", "log", "csv", "tsv", "srt", "vtt", "ass", "nfo", "adoc", "asm", "fs", "sed", "sln", "make", "gitignore", "gitattributes"];
        let without: Vec<_> = EXTENSIONS.iter().filter(|e| !plain.contains(e) && name_of(&format!("a.{e}")).is_none()).collect();
        assert!(without.is_empty(), "{without:?}");
    }

    /// The colour of the piece `word` starts in.
    fn colour(ext: &str, text: &str, word: &str) -> u32 {
        let spans = syntax_highlight(Path::new(&format!("a.{ext}")), text, true).unwrap();
        let (line, at) = text.lines().enumerate().find_map(|(i, l)| l.find(word).map(|at| (i, at))).unwrap();
        spans[line].iter().find(|(r, _)| r.contains(&at)).unwrap().1
    }

    #[test]
    fn comments_strings_and_words_of_typescript_are_told_apart() {
        let text = "/* one\ntwo */ const name: string = \"it\";\nplain // note\n`a\nb` done\n";
        let (comment, plain) = (colour("ts", text, "one"), colour("ts", text, "plain"));
        assert_ne!(comment, plain);
        assert_eq!(colour("ts", text, "two"), comment, "a comment over two lines");
        assert_eq!(colour("ts", text, "note"), comment);
        assert_ne!(colour("ts", text, "const"), plain);
        let string = colour("ts", text, "it");
        assert_ne!(string, plain);
        assert_eq!(colour("ts", text, "b`"), string, "a string between backticks over two lines");
        assert_eq!(colour("ts", text, "done"), plain);
    }

    #[test]
    fn an_apostrophe_in_the_text_of_a_page_colours_no_more_than_its_line() {
        assert_eq!(colour("jsx", "<p>don't</p>\nplain\n", "plain"), colour("jsx", "plain\n", "plain"));
    }

    #[test]
    fn a_settings_file_has_its_sections_names_and_comments() {
        let text = "# note\n[Main]\npath = C:\\x\nword\n";
        let plain = colour("toml", text, "word");
        for part in ["note", "[Main]", "path"] {
            assert_ne!(colour("toml", text, part), plain, "{part}");
        }
        let quoted = "a = 'C:\\x'\nb = \"y\"\nword\n";
        assert_eq!(colour("toml", quoted, "C:"), colour("toml", quoted, "y"));
        assert_eq!(colour("ini", "a = it's\nword\n", "word"), colour("ini", "word\n", "word"));
    }
}
