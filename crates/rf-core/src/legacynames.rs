//! The code page of an archive's old names. A ZIP without the UTF-8 flag doesn't say which code page its names are in; the user's
//! own region is the usual answer, but a Chinese, Japanese or Korean archive opened on a PC of another region then shows
//! mojibake (issue 5201). All the names together mostly tell.

use encoding_rs::{
    BIG5, EUC_KR, Encoding, GBK, SHIFT_JIS, WINDOWS_1250, WINDOWS_1251, WINDOWS_1252, WINDOWS_1253, WINDOWS_1254, WINDOWS_1255, WINDOWS_1256, WINDOWS_1257, WINDOWS_1258,
};

/// Reads a name in the code page that was found; `None` when its bytes don't fit it.
pub type Decoder = Box<dyn Fn(&[u8]) -> Option<String> + Send + Sync>;

/// Fewer different characters than this say too little about the language.
const MIN_CHARS: usize = 4;

/// The code page of `names` when they are clearly Chinese, Japanese or Korean, else `None`.
///
/// chardetng alone is not enough: it knows Windows' European code pages, not the DOS ones old ZIPs use, and takes a few French
/// or Greek names for Chinese. Such names decode into rare characters, so nearly all of them have to be everyday ones.
pub fn guess(names: &[&[u8]]) -> Option<Decoder> {
    let mut d = chardetng::EncodingDetector::new();
    for n in names {
        d.feed(n, false);
        d.feed(b"\n", false);
    }
    d.feed(b"", true);
    let enc = d.guess(None, false);
    if ![GBK, BIG5, SHIFT_JIS, EUC_KR].contains(&enc) {
        return None;
    }
    let mut chars = std::collections::HashSet::new();
    for n in names {
        chars.extend(decode(enc, n)?.chars().filter(|c| !c.is_ascii() && !is_punctuation(*c)));
    }
    let common = chars.iter().filter(|c| is_common(enc, **c)).count();
    (chars.len() >= MIN_CHARS && common * 10 >= chars.len() * 9).then(|| Box::new(move |n: &[u8]| decode(enc, n)) as Decoder)
}

/// `name` read in Windows' code page 932, 936, 949 or 950; `None` for any other page, and when the bytes don't fit it.
pub fn east_asian(page: u32, name: &[u8]) -> Option<String> {
    let enc = match page {
        932 => SHIFT_JIS,
        936 => GBK,
        949 => EUC_KR,
        950 => BIG5,
        _ => return None,
    };
    decode(enc, name)
}

/// `text` in one of Windows' ANSI pages (1250 to 1258) or in 932, 936, 949 or 950; `None` for any other page, and when the page lacks
/// one of its letters. For the password of a ZIP made on Windows (issue 6662).
pub fn encode(page: u32, text: &str) -> Option<Vec<u8>> {
    let enc = match page {
        932 => SHIFT_JIS,
        936 => GBK,
        949 => EUC_KR,
        950 => BIG5,
        1250 => WINDOWS_1250,
        1251 => WINDOWS_1251,
        1252 => WINDOWS_1252,
        1253 => WINDOWS_1253,
        1254 => WINDOWS_1254,
        1255 => WINDOWS_1255,
        1256 => WINDOWS_1256,
        1257 => WINDOWS_1257,
        1258 => WINDOWS_1258,
        _ => return None,
    };
    let (bytes, _, lacks) = enc.encode(text);
    (!lacks).then(|| bytes.into_owned())
}

fn decode(enc: &'static Encoding, name: &[u8]) -> Option<String> {
    enc.decode_without_bom_handling_and_without_replacement(name).map(|s| s.into_owned())
}

/// Brackets, commas and full width letters, which say nothing about the language.
fn is_punctuation(c: char) -> bool {
    matches!(c, '\u{2010}'..='\u{203f}' | '\u{3000}'..='\u{303f}' | '\u{ff00}'..='\u{ff60}')
}

/// In the part of the code page that holds the everyday characters (level 1 of each standard, plus kana).
fn is_common(enc: &'static Encoding, c: char) -> bool {
    if enc == SHIFT_JIS && matches!(c, '\u{3040}'..='\u{30ff}') {
        return true;
    }
    let mut buf = [0; 4];
    let (bytes, _, _) = enc.encode(c.encode_utf8(&mut buf));
    let [lead, trail] = bytes[..] else { return false };
    if enc == GBK {
        (0xB0..=0xD7).contains(&lead) && trail >= 0xA1
    } else if enc == BIG5 {
        (0xA4..=0xC6).contains(&lead)
    } else if enc == SHIFT_JIS {
        (0x88..=0x98).contains(&lead)
    } else {
        (0xB0..=0xC8).contains(&lead) && trail >= 0xA1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(raw: &[Vec<u8>]) -> Option<Vec<String>> {
        let names: Vec<&[u8]> = raw.iter().map(Vec::as_slice).collect();
        let d = guess(&names)?;
        names.iter().map(|n| d(n)).collect()
    }

    #[test]
    fn writes_a_password_in_the_page_of_a_region() {
        for (page, text, bytes) in [(1250, "zażółć", &b"za\xBF\xF3\xB3\xE6"[..]), (1251, "пароль", b"\xEF\xE0\xF0\xEE\xEB\xFC"), (1254, "şifre", b"\xFEifre"), (936, "密码", b"\xC3\xDC\xC2\xEB")] {
            assert_eq!(encode(page, text).as_deref(), Some(bytes), "{page}");
        }
        assert_eq!(encode(1252, "zażółć"), None, "a letter that the page lacks is never replaced by another");
        assert_eq!(encode(852, "zażółć"), None, "an OEM page is not one of these");
    }

    #[test]
    fn reads_the_four_code_pages_by_their_number() {
        for (page, bytes, name) in [(936, &b"\xD2\xC7\xB1\xED/"[..], "仪表/"), (932, b"\x95\x5C.txt", "表.txt"), (949, b"\xC7\xD1\xB1\xDB", "한글"), (950, b"\xA4\xA4\xA4\xE5", "中文")] {
            assert_eq!(east_asian(page, bytes).as_deref(), Some(name), "{page}");
        }
        assert_eq!(east_asian(857, b"\x9E"), None);
        assert_eq!(east_asian(936, b"\xFF\xFF"), None, "bytes that are no letters there");
    }

    #[test]
    fn finds_chinese_japanese_and_korean() {
        for (enc, names) in [
            (GBK, ["迁移/", "迁移/会议记录（2024）.docx", "迁移/plan.txt"]),
            (BIG5, ["新增資料夾/", "新增資料夾/會議記錄.docx", "照片.zip"]),
            (SHIFT_JIS, ["新しいフォルダー/", "会議資料.docx", "テスト.txt"]),
            (EUC_KR, ["새폴더/", "새폴더/회의록.docx", "사진.jpg"]),
        ] {
            let raw: Vec<Vec<u8>> = names.iter().map(|n| enc.encode(n).0.into_owned()).collect();
            assert_eq!(read(&raw).expect(enc.name()), names, "{}", enc.name());
        }
    }

    #[test]
    fn leaves_other_languages_and_too_little_text_alone() {
        // DOS code pages: "Élèves.xls", "Modèle.doc", "Congés.xls" (850) and "Şirket", "Özgeçmiş.doc", "Bütçe" (857)
        let french: [&[u8]; 3] = [b"\x90l\x8Aves.xls", b"Mod\x8Ale.doc", b"Cong\x82s.xls"];
        let turkish: [&[u8]; 3] = [b"\x9Eirket", b"\x99zge\x87mi\x9F.doc", b"B\x81t\x87e"];
        // "Отчет.docx", "Договор.pdf" (866)
        let russian: [&[u8]; 2] = [b"\x8E\xE2\xE7\xA5\xE2.docx", b"\x84\xAE\xA3\xAE\xA2\xAE\xE0.pdf"];
        assert!(guess(&french).is_none());
        assert!(guess(&turkish).is_none());
        assert!(guess(&russian).is_none());
        // two characters, however often they come back
        let one = GBK.encode("照片").0.into_owned();
        assert!(guess(&[&one, &one, &one]).is_none());
        assert!(guess(&[]).is_none());
    }
}
