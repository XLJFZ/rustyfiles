//! Windows programs and libraries (EXE, DLL...) on a Linux disk: the architecture, and what the version resource says (file version,
//! product, company, description). Windows reads that resource itself; here it is read from the file. Read-only.

use std::fs::File;
use std::os::unix::fs::FileExt;
use std::path::Path;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PeInfo {
    pub arch: &'static str,
    pub version: Option<String>,
    pub product: Option<String>,
    pub company: Option<String>,
    pub description: Option<String>,
    pub product_version: Option<String>,
    pub copyright: Option<String>,
    pub original_filename: Option<String>,
    /// Windows spells the language's name out; it stays empty here.
    pub language: Option<String>,
    pub trademarks: Option<String>,
    pub internal_name: Option<String>,
}

/// The type of a version resource (`RT_VERSION`).
const RT_VERSION: u32 = 16;
/// Most bytes read for one version resource (they are a few hundred bytes to a few KB).
const VERSION_MAX: u32 = 1 << 20;

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at.checked_add(2)?)?.try_into().ok()?))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

fn machine_name(m: u16) -> &'static str {
    match m {
        0x8664 => "x64",
        0x014c => "x86",
        0xaa64 => "ARM64",
        0x01c4 => "ARM",
        0xa641 => "ARM64EC",
        0x0200 => "IA-64",
        _ => "?",
    }
}

fn read(f: &File, at: u64, len: usize) -> Option<Vec<u8>> {
    let mut b = vec![0u8; len];
    f.read_exact_at(&mut b, at).ok()?;
    Some(b)
}

/// `None` when the file is no Windows program.
pub fn info(path: &Path) -> Option<PeInfo> {
    // (a pipe would never answer)
    if !std::fs::metadata(path).ok()?.is_file() {
        return None;
    }
    let f = File::open(path).ok()?;
    let dos = read(&f, 0, 0x40).filter(|d| d.starts_with(b"MZ"))?;
    let pe = u64::from(u32_at(&dos, 0x3c)?);
    let head = read(&f, pe, 24).filter(|h| h.starts_with(b"PE\0\0"))?;
    let mut out = PeInfo { arch: machine_name(u16_at(&head, 4)?), ..Default::default() };
    if let Some(v) = version_resource(&f, pe, &head) {
        read_version(&v, &mut out);
    }
    Some(out)
}

/// The bytes of the version resource: the resource folders go type, name, language, and the first name and language are taken.
fn version_resource(f: &File, pe: u64, head: &[u8]) -> Option<Vec<u8>> {
    let (sections, optional) = (usize::from(u16_at(head, 6)?), usize::from(u16_at(head, 20)?));
    let opt = read(f, pe + 24, optional)?;
    // the third of the data directories, which stand further on in a 64-bit file
    let dirs = if u16_at(&opt, 0)? == 0x20b { 112 } else { 96 };
    let resources = u32_at(&opt, dirs + 16).filter(|&rva| rva != 0)?;
    let table = read(f, pe + 24 + optional as u64, sections * 40)?;
    // where an address of the loaded program is in the file
    let place = |rva: u32| {
        table.chunks_exact(40).find_map(|s| {
            let (start, size, raw) = (u32_at(s, 12)?, u32_at(s, 16)?, u32_at(s, 20)?);
            let within = rva.checked_sub(start).filter(|&d| d < size)?;
            Some(u64::from(raw) + u64::from(within))
        })
    };
    let base = place(resources)?;
    let entry = |dir: u32, id: Option<u32>| {
        let h = read(f, base + u64::from(dir), 16)?;
        let n = usize::from(u16_at(&h, 12)?) + usize::from(u16_at(&h, 14)?);
        let list = read(f, base + u64::from(dir) + 16, n * 8)?;
        list.chunks_exact(8).find(|e| id.is_none_or(|id| u32_at(e, 0) == Some(id))).and_then(|e| u32_at(e, 4))
    };
    // (the top bit says that another folder follows)
    let folder = |at: u32| (at & 0x8000_0000 != 0).then_some(at & 0x7fff_ffff);
    let names = folder(entry(0, Some(RT_VERSION))?)?;
    let languages = folder(entry(names, None)?)?;
    let data = read(f, base + u64::from(entry(languages, None)?), 8)?;
    let size = u32_at(&data, 4).filter(|&s| s <= VERSION_MAX)?;
    read(f, place(u32_at(&data, 0)?)?, size as usize)
}

/// One block of the version resource: its name, its value and the blocks inside it.
struct Block<'a> {
    key: String,
    value: &'a [u8],
    inside: &'a [u8],
}

fn text(b: &[u8]) -> String {
    let units: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&u| u != 0).collect();
    String::from_utf16_lossy(&units)
}

/// The blocks that stand one after the other in `b`, each at a multiple of four bytes.
fn blocks(mut b: &[u8]) -> Vec<Block<'_>> {
    let mut out = Vec::new();
    while let Some(len) = u16_at(b, 0).map(usize::from).filter(|&n| n >= 8 && n <= b.len()) {
        let block = &b[..len];
        let words = u16_at(block, 4) == Some(1);
        let size = u16_at(block, 2).map_or(0, usize::from) * if words { 2 } else { 1 };
        let key = text(&block[6..]);
        let start = (6 + (key.encode_utf16().count() + 1) * 2).next_multiple_of(4).min(len);
        let end = (start + size).min(len);
        out.push(Block { key, value: &block[start..end], inside: &block[end.next_multiple_of(4).min(len)..] });
        b = &b[len.next_multiple_of(4).min(b.len())..];
    }
    out
}

fn read_version(bytes: &[u8], out: &mut PeInfo) {
    let Some(root) = blocks(bytes).into_iter().next() else { return };
    // the numbers: after a signature and the structure's own version
    if u32_at(root.value, 0) == Some(0xFEEF_04BD)
        && let (Some(high), Some(low)) = (u32_at(root.value, 8), u32_at(root.value, 12))
    {
        out.version = Some(format!("{}.{}.{}.{}", high >> 16, high & 0xffff, low >> 16, low & 0xffff));
    }
    let parts = blocks(root.inside);
    // the texts in the language the file names first, else in the first one it has
    let named = parts.iter().filter(|p| p.key == "VarFileInfo").flat_map(|p| blocks(p.inside)).find_map(|v| {
        Some(format!("{:04x}{:04x}", u16_at(v.value, 0)?, u16_at(v.value, 2)?))
    });
    let tables: Vec<Block> = parts.iter().filter(|p| p.key == "StringFileInfo").flat_map(|p| blocks(p.inside)).collect();
    let Some(table) = tables.iter().find(|t| named.as_ref().is_some_and(|n| t.key.eq_ignore_ascii_case(n))).or(tables.first()) else { return };
    for s in blocks(table.inside) {
        let field = match s.key.as_str() {
            "ProductName" => &mut out.product,
            "CompanyName" => &mut out.company,
            "FileDescription" => &mut out.description,
            "ProductVersion" => &mut out.product_version,
            "LegalCopyright" => &mut out.copyright,
            "OriginalFilename" => &mut out.original_filename,
            "LegalTrademarks" => &mut out.trademarks,
            "InternalName" => &mut out.internal_name,
            _ => continue,
        };
        *field = Some(text(s.value).trim().to_string()).filter(|t| !t.is_empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(key: &str, words: bool, value: &[u8], inside: &[Vec<u8>]) -> Vec<u8> {
        let mut b = vec![0u8; 6];
        b.extend(key.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
        b.resize(b.len().next_multiple_of(4), 0);
        b.extend(value);
        for i in inside {
            b.resize(b.len().next_multiple_of(4), 0);
            b.extend(i);
        }
        let len = b.len() as u16;
        b[..2].copy_from_slice(&len.to_le_bytes());
        b[2..4].copy_from_slice(&((value.len() / if words { 2 } else { 1 }) as u16).to_le_bytes());
        b[4] = words as u8;
        b
    }

    fn string(key: &str, value: &str) -> Vec<u8> {
        block(key, true, &value.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<u8>>(), &[])
    }

    /// A program with nothing in it but a version resource.
    fn program(wide: bool) -> Vec<u8> {
        let mut fixed = vec![0u8; 52];
        fixed[..4].copy_from_slice(&0xFEEF_04BDu32.to_le_bytes());
        fixed[8..12].copy_from_slice(&(10u32 << 16 | 2).to_le_bytes());
        fixed[12..16].copy_from_slice(&(345u32 << 16 | 6).to_le_bytes());
        let english = block("040904b0", true, &[], &[string("ProductName", "English")]);
        let turkish = block("041f04b0", true, &[], &[string("CompanyName", "Şirket A.Ş."), string("ProductName", "Örnek"), string("LegalTrademarks", "")]);
        let version = block("VS_VERSION_INFO", false, &fixed, &[
            block("StringFileInfo", true, &[], &[english, turkish]),
            block("VarFileInfo", true, &[], &[block("Translation", false, &[0x1f, 0x04, 0xb0, 0x04], &[])]),
        ]);
        let u32s = |v: &[u32]| v.iter().flat_map(|n| n.to_le_bytes()).collect::<Vec<u8>>();
        // three folders of one entry each, the entry of the data, the data; loaded at 0x2000
        let mut rsrc = Vec::new();
        for (id, next) in [(RT_VERSION, 0x8000_0018), (1, 0x8000_0030), (0x41f, 0x48)] {
            rsrc.extend(u32s(&[0, 0, 0, 1 << 16, id, next]));
        }
        rsrc.extend(u32s(&[0x2058, version.len() as u32, 0, 0]));
        rsrc.extend(&version);
        let (dirs, magic, machine) = if wide { (112usize, 0x20bu16, 0x8664u16) } else { (96, 0x10b, 0x014c) };
        let mut opt = vec![0u8; dirs + 128];
        opt[..2].copy_from_slice(&magic.to_le_bytes());
        opt[dirs + 16..dirs + 20].copy_from_slice(&0x2000u32.to_le_bytes());
        let mut f = vec![0u8; 0x80];
        f[..2].copy_from_slice(b"MZ");
        f[0x3c] = 0x80;
        f.extend(b"PE\0\0");
        f.extend(machine.to_le_bytes());
        f.extend(1u16.to_le_bytes());
        f.extend([0; 12]);
        f.extend((opt.len() as u16).to_le_bytes());
        f.extend([0; 2]);
        f.extend(&opt);
        f.extend(b".rsrc\0\0\0");
        f.extend(u32s(&[rsrc.len() as u32, 0x2000, rsrc.len() as u32, 0x400, 0, 0, 0, 0]));
        f.resize(0x400, 0);
        f.extend(&rsrc);
        f
    }

    #[test]
    fn a_windows_program_says_what_it_is() {
        let dir = std::env::temp_dir().join(format!("rf-pe-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("setup.exe");
        for (wide, arch) in [(true, "x64"), (false, "x86")] {
            let whole = program(wide);
            std::fs::write(&p, &whole).unwrap();
            let want = PeInfo { arch, version: Some("10.2.345.6".into()), product: Some("Örnek".into()), company: Some("Şirket A.Ş.".into()), ..Default::default() };
            assert_eq!(info(&p), Some(want));
            // cut anywhere it is still no reason to stop the program
            for n in 0..whole.len() {
                std::fs::write(&p, &whole[..n]).unwrap();
                let _ = info(&p);
            }
        }
        std::fs::write(&p, "#!/bin/sh\n").unwrap();
        assert_eq!(info(&p), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
