//! What a Linux / Android / embedded program says about itself (ELF header, program headers and
//! the dynamic section), for DirectLook's info card. Reads the first part of the file only.
//! Shared by the Windows and the Linux app.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ElfInfo {
    /// 32 or 64.
    pub bits: u8,
    pub little_endian: bool,
    /// "x86-64", "AArch64", "ARM", "RISC-V"…
    pub machine: String,
    pub kind: Kind,
    /// "Linux", "FreeBSD"… (when the header says; most say System V)
    pub os: Option<&'static str>,
    /// The loader it runs with ("/lib64/ld-linux-x86-64.so.2").
    pub interpreter: Option<String>,
    /// Its own library name (DT_SONAME).
    pub soname: Option<String>,
    /// The libraries it needs (DT_NEEDED).
    pub needed: Vec<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Unknown,
    /// An object file (.o).
    Relocatable,
    Executable,
    /// A shared library (.so).
    Shared,
    /// A core dump.
    Core,
}

pub fn is_elf(path: &Path) -> bool {
    // (opening a named pipe waits for somebody to write to it)
    if !std::fs::metadata(path).is_ok_and(|m| m.is_file()) {
        return false;
    }
    let mut m = [0u8; 4];
    std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut m)).is_ok() && m == *b"\x7fELF"
}

/// Up to this much of the file is read first (the headers are near the start).
const MAX_READ: u64 = 16 << 20;
/// Up to this much of the dynamic section or the string table is read when it lies further on.
const MAX_PART: u64 = 1 << 20;
/// Of a bigger string table only the names asked for are read, up to this much for each.
const MAX_NAME: u64 = 4 << 10;
/// Parts read in all: the dynamic section, and the string table or that many names from it.
const MAX_PARTS: usize = 64;

pub fn info(path: &Path) -> Option<ElfInfo> {
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.seek(SeekFrom::End(0)).ok()?;
    f.seek(SeekFrom::Start(0)).ok()?;
    let mut b = Vec::new();
    (&mut f).take(len.min(MAX_READ)).read_to_end(&mut b).ok()?;
    // a bigger program keeps its dynamic section after its code, past the part read above, and a Go
    // program its string table too: they are read where they are, so that the libraries it needs
    // are still listed
    let mut parts: Vec<(u64, Vec<u8>)> = Vec::new();
    loop {
        let (info, beyond) = parse_parts(&b, &parts)?;
        // (a part that is still asked for after it was read is not in the file)
        let Some((off, size)) = beyond.filter(|(off, _)| parts.len() < MAX_PARTS && parts.iter().all(|(at, _)| at != off)) else { return Some(info) };
        let mut d = Vec::new();
        if f.seek(SeekFrom::Start(off)).is_err() || (&mut f).take(size.min(MAX_PART)).read_to_end(&mut d).is_err() {
            return Some(info);
        }
        parts.push((off, d));
    }
}

pub fn parse(b: &[u8]) -> Option<ElfInfo> {
    parse_parts(b, &[]).map(|(i, _)| i)
}

/// `b` is the start of the file and `parts` other parts of it, each with its offset. Also answers
/// which part of the file is still missing: the dynamic section, then its string table (or, when
/// that is a big one, the next name in it).
fn parse_parts(b: &[u8], parts: &[(u64, Vec<u8>)]) -> Option<(ElfInfo, Option<(u64, u64)>)> {
    if b.get(..4)? != b"\x7fELF" {
        return None;
    }
    let bits = match b.get(4)? {
        1 => 32,
        2 => 64,
        _ => return None,
    };
    let le = match b.get(5)? {
        1 => true,
        2 => false,
        _ => return None,
    };
    // the bytes from offset `o` on, in the part that holds it
    let from = |o: usize| -> Option<&[u8]> {
        let part = parts.iter().find_map(|(at, p)| p.get(o.checked_sub(usize::try_from(*at).ok()?)?..).filter(|p| !p.is_empty()));
        part.or_else(|| b.get(o..))
    };
    let get = |o: usize, n: usize| from(o)?.get(..n);
    let u16_at = |o: usize| -> Option<u64> {
        let s: [u8; 2] = get(o, 2)?.try_into().ok()?;
        Some(if le { u16::from_le_bytes(s) } else { u16::from_be_bytes(s) } as u64)
    };
    let u32_at = |o: usize| -> Option<u64> {
        let s: [u8; 4] = get(o, 4)?.try_into().ok()?;
        Some(if le { u32::from_le_bytes(s) } else { u32::from_be_bytes(s) } as u64)
    };
    let u64_at = |o: usize| -> Option<u64> {
        let s: [u8; 8] = get(o, 8)?.try_into().ok()?;
        Some(if le { u64::from_le_bytes(s) } else { u64::from_be_bytes(s) })
    };
    let word = |o: usize| if bits == 64 { u64_at(o) } else { u32_at(o) };
    let os = match b.get(7)? {
        3 => Some("Linux"),
        6 => Some("Solaris"),
        9 => Some("FreeBSD"),
        12 => Some("OpenBSD"),
        2 => Some("NetBSD"),
        _ => None,
    };
    let ty = u16_at(16)?;
    let machine = machine_name(u16_at(18)?);
    let (phoff, phentsize, phnum) = if bits == 64 { (u64_at(32)?, u16_at(54)?, u16_at(56)?) } else { (u32_at(28)?, u16_at(42)?, u16_at(44)?) };
    let mut out = ElfInfo { bits, little_endian: le, machine, os, ..Default::default() };
    // program headers: the loader, the loadable segments (to map addresses to file offsets) and
    // the dynamic section
    let mut loads: Vec<(u64, u64, u64)> = Vec::new(); // (vaddr, offset, filesz)
    let mut dynamic: Option<(u64, u64)> = None;
    for k in 0..phnum.min(512) {
        let h = (phoff + k * phentsize) as usize;
        // (a file cut short: what was read so far stands)
        let ph = || -> Option<(u64, u64, u64, u64)> {
            let p_type = u32_at(h)?;
            let (offset, vaddr, filesz) = if bits == 64 { (u64_at(h + 8)?, u64_at(h + 16)?, u64_at(h + 32)?) } else { (u32_at(h + 4)?, u32_at(h + 8)?, u32_at(h + 16)?) };
            Some((p_type, offset, vaddr, filesz))
        };
        let Some((p_type, offset, vaddr, filesz)) = ph() else { break };
        match p_type {
            1 => loads.push((vaddr, offset, filesz)),
            2 => dynamic = Some((offset, filesz)),
            3 => {
                if let Some(s) = b.get(offset as usize..offset.saturating_add(filesz) as usize) {
                    out.interpreter = s.split(|&c| c == 0).next().map(|s| String::from_utf8_lossy(s).into_owned());
                }
            }
            _ => {}
        }
    }
    out.kind = match ty {
        1 => Kind::Relocatable,
        2 => Kind::Executable,
        // a position-independent program is a "shared object" with a loader
        3 if out.interpreter.is_some() => Kind::Executable,
        3 => Kind::Shared,
        4 => Kind::Core,
        _ => Kind::Unknown,
    };
    let mut beyond = None;
    if let Some((off, size)) = dynamic {
        const FLAGS_1: u64 = 0x6fff_fffb;
        const PIE: u64 = 0x0800_0000;
        let ent = if bits == 64 { 16 } else { 8 };
        let (mut strtab, mut strsz, mut needed, mut soname) = (None, None, Vec::new(), None);
        for k in 0..(size / ent).min(4096) {
            let e = (off + k * ent) as usize;
            let (Some(tag), Some(val)) = (word(e), word(e + ent as usize / 2)) else { break };
            match tag {
                0 => break,
                1 => needed.push(val),
                5 => strtab = Some(val),
                10 => strsz = Some(val),
                14 => soname = Some(val),
                // a program with all its libraries inside has no loader, only this mark tells it from a library
                FLAGS_1 if val & PIE != 0 && out.kind == Kind::Shared => out.kind = Kind::Executable,
                _ => {}
            }
        }
        if let Some(addr) = strtab {
            // the string table's address → where it is in the file
            if let Some(base) = loads.iter().find(|(v, _, sz)| addr >= *v && addr < v + sz).map(|(v, o, _)| addr - v + o) {
                // (a name read up to its end; the end of one part can cut it that another part has whole)
                let whole = |i: u64| -> Option<&[u8]> {
                    let o = usize::try_from(base.checked_add(i)?).ok()?;
                    let near = parts.iter().filter_map(|(at, p)| p.get(o.checked_sub(usize::try_from(*at).ok()?)?..));
                    near.chain(b.get(o..)).find_map(|st| Some(&st[..memchr::memchr(0, st)?]))
                };
                let s = |i: u64| whole(i).map(|n| String::from_utf8_lossy(n).into_owned());
                let missing = needed.iter().copied().chain(soname).find(|&i| whole(i).is_none());
                out.needed = needed.into_iter().filter_map(s).filter(|n| !n.is_empty()).collect();
                out.soname = soname.and_then(s);
                // a program that exports its functions (pandoc) has a string table of tens of megabytes, with these names anywhere
                // in it: only the names are read then (issue #8551)
                if let (Some(i), Some(size)) = (missing, strsz.filter(|&n| n > 0)) {
                    beyond = Some(if size <= MAX_PART { (base, size) } else { (base.saturating_add(i), MAX_NAME) });
                }
            }
        }
        let size = size.min(MAX_PART);
        if size > 0 && get(off as usize, size as usize).is_none() {
            beyond = Some((off, size));
        }
    }
    Some((out, beyond))
}

fn machine_name(m: u64) -> String {
    match m {
        3 => "x86",
        62 => "x86-64",
        40 => "ARM",
        183 => "AArch64",
        243 => "RISC-V",
        8 => "MIPS",
        20 => "PowerPC",
        21 => "PowerPC 64",
        22 => "S/390",
        2 => "SPARC",
        43 => "SPARC V9",
        50 => "IA-64",
        258 => "LoongArch",
        247 => "BPF",
        94 => "Xtensa",
        83 => "AVR",
        105 => "MSP430",
        _ => return format!("{m}"),
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A hand-made 64-bit little-endian PIE: interpreter, a load segment holding the string
    /// table, and a dynamic section naming two libraries and its own name.
    #[test]
    fn reads_a_program() {
        let mut b = vec![0u8; 0x400];
        b[..4].copy_from_slice(b"\x7fELF");
        b[4] = 2;
        b[5] = 1;
        b[7] = 3;
        b[16..18].copy_from_slice(&3u16.to_le_bytes()); // ET_DYN
        b[18..20].copy_from_slice(&62u16.to_le_bytes()); // x86-64
        b[32..40].copy_from_slice(&64u64.to_le_bytes()); // phoff
        b[54..56].copy_from_slice(&56u16.to_le_bytes());
        b[56..58].copy_from_slice(&3u16.to_le_bytes());
        let ph = |b: &mut Vec<u8>, k: usize, ty: u32, off: u64, vaddr: u64, sz: u64| {
            let h = 64 + k * 56;
            b[h..h + 4].copy_from_slice(&ty.to_le_bytes());
            b[h + 8..h + 16].copy_from_slice(&off.to_le_bytes());
            b[h + 16..h + 24].copy_from_slice(&vaddr.to_le_bytes());
            b[h + 32..h + 40].copy_from_slice(&sz.to_le_bytes());
        };
        let interp = b"/lib64/ld-linux-x86-64.so.2\0";
        b[0x200..0x200 + interp.len()].copy_from_slice(interp);
        ph(&mut b, 0, 3, 0x200, 0x200, interp.len() as u64);
        // strings at file 0x300, mapped at 0x10300
        let strs = b"\0libc.so.6\0libm.so.6\0libornek.so.1\0";
        b[0x300..0x300 + strs.len()].copy_from_slice(strs);
        ph(&mut b, 1, 1, 0, 0x10000, 0x400);
        // dynamic at 0x280: NEEDED 1, NEEDED 11, SONAME 21, STRTAB 0x10300, NULL
        let dy = [(1u64, 1u64), (1, 11), (14, 21), (5, 0x10300), (0, 0)];
        for (k, (t, v)) in dy.iter().enumerate() {
            b[0x280 + k * 16..0x288 + k * 16].copy_from_slice(&t.to_le_bytes());
            b[0x288 + k * 16..0x290 + k * 16].copy_from_slice(&v.to_le_bytes());
        }
        ph(&mut b, 2, 2, 0x280, 0x10280, 80);
        let i = parse(&b).unwrap();
        assert_eq!((i.bits, i.little_endian, i.machine.as_str(), i.kind, i.os), (64, true, "x86-64", Kind::Executable, Some("Linux")));
        assert_eq!(i.interpreter.as_deref(), Some("/lib64/ld-linux-x86-64.so.2"));
        assert_eq!(i.needed, ["libc.so.6", "libm.so.6"]);
        assert_eq!(i.soname.as_deref(), Some("libornek.so.1"));
        // without a loader it is a library, unless it is marked as a program (a static one, as Rust makes for musl)
        b[64..68].fill(0);
        assert_eq!(parse(&b).map(|i| i.kind), Some(Kind::Shared));
        b[0x2C0..0x2C8].copy_from_slice(&0x6fff_fffbu64.to_le_bytes());
        b[0x2C8..0x2D0].copy_from_slice(&0x0800_0001u64.to_le_bytes());
        assert_eq!(parse(&b).map(|i| (i.kind, i.interpreter)), Some((Kind::Executable, None)));
        // cut short: no panic, still the header
        assert_eq!(parse(&b[..80]).map(|i| i.machine), Some("x86-64".into()));
        assert!(parse(b"MZ\x90\0").is_none());
    }

    /// A program bigger than the part read at first keeps its dynamic section after its code, past
    /// that part, and a Go program its string table too: the libraries it needs are still listed.
    #[test]
    fn a_big_programs_libraries_are_listed() {
        let far = MAX_READ + 0x1000;
        for strings_far in [false, true] {
            let mut head = vec![0u8; 0x400];
            head[..4].copy_from_slice(b"\x7fELF");
            head[4] = 2;
            head[5] = 1;
            head[16..18].copy_from_slice(&3u16.to_le_bytes()); // ET_DYN
            head[18..20].copy_from_slice(&62u16.to_le_bytes());
            head[32..40].copy_from_slice(&64u64.to_le_bytes());
            head[54..56].copy_from_slice(&56u16.to_le_bytes());
            head[56..58].copy_from_slice(&4u16.to_le_bytes());
            let ph = |b: &mut Vec<u8>, k: usize, ty: u32, off: u64, vaddr: u64, sz: u64| {
                let h = 64 + k * 56;
                b[h..h + 4].copy_from_slice(&ty.to_le_bytes());
                b[h + 8..h + 16].copy_from_slice(&off.to_le_bytes());
                b[h + 16..h + 24].copy_from_slice(&vaddr.to_le_bytes());
                b[h + 32..h + 40].copy_from_slice(&sz.to_le_bytes());
            };
            let interp = b"/lib64/ld-linux-x86-64.so.2\0";
            head[0x200..0x200 + interp.len()].copy_from_slice(interp);
            ph(&mut head, 0, 3, 0x200, 0x200, interp.len() as u64);
            ph(&mut head, 1, 1, 0, 0, 0x400);
            ph(&mut head, 2, 1, far, far, 0x1000);
            // the strings near the start, as C linkers put them, or after the dynamic section
            let strs = b"\0libc.so.6\0libm.so.6\0";
            let str_at = if strings_far { far + 0x100 } else { 0x300 };
            if !strings_far {
                head[0x300..0x300 + strs.len()].copy_from_slice(strs);
            }
            // the dynamic section past the first part: NEEDED 1, NEEDED 11, STRTAB, STRSZ, NULL
            let mut dynamic = Vec::new();
            for (t, v) in [(1u64, 1u64), (1, 11), (5, str_at), (10, strs.len() as u64), (0, 0)] {
                dynamic.extend_from_slice(&t.to_le_bytes());
                dynamic.extend_from_slice(&v.to_le_bytes());
            }
            ph(&mut head, 3, 2, far, far, dynamic.len() as u64);
            let path = std::env::temp_dir().join(format!("rf-elf-big-{}-{strings_far}", std::process::id()));
            {
                use std::io::Write;
                let mut f = std::fs::File::create(&path).unwrap();
                f.set_len(far + 0x1000).unwrap();
                f.write_all(&head).unwrap();
                f.seek(SeekFrom::Start(far)).unwrap();
                f.write_all(&dynamic).unwrap();
                if strings_far {
                    f.seek(SeekFrom::Start(str_at)).unwrap();
                    f.write_all(strs).unwrap();
                }
            }
            let i = info(&path);
            let _ = std::fs::remove_file(&path);
            let i = i.unwrap();
            assert_eq!(i.kind, Kind::Executable);
            assert_eq!(i.needed, ["libc.so.6", "libm.so.6"], "strings after the dynamic section: {strings_far}");
        }
    }

    /// pandoc has a string table of 40 MB that begins in the part read at first, with the names of its libraries all over it.
    #[test]
    fn the_libraries_named_far_into_a_big_string_table_are_listed() {
        // (where each name is in the table: the start, over the end of the part read at first, and two close together after it)
        let table = 0x200u64;
        let size = MAX_READ + 0x40_0000;
        let far = MAX_READ + 0x20_0000;
        let names = [(1, "libc.so.6"), (MAX_READ - table - 4, "libz.so.1"), (far, "libm.so.6"), (far + MAX_NAME - 4, "libgmp.so.10")];
        let dynamic_at = table + size;
        let mut dynamic = Vec::new();
        let needed = names.iter().map(|&(at, _)| (1u64, at));
        for (t, v) in needed.chain([(14, far + 0x1_0000), (5, table), (10, size), (0, 0)]) {
            dynamic.extend_from_slice(&t.to_le_bytes());
            dynamic.extend_from_slice(&v.to_le_bytes());
        }
        let mut head = vec![0u8; table as usize];
        head[..6].copy_from_slice(b"\x7fELF\x02\x01");
        head[16..18].copy_from_slice(&3u16.to_le_bytes()); // ET_DYN
        head[18..20].copy_from_slice(&62u16.to_le_bytes());
        head[32..40].copy_from_slice(&64u64.to_le_bytes());
        head[54..56].copy_from_slice(&56u16.to_le_bytes());
        head[56..58].copy_from_slice(&2u16.to_le_bytes());
        for (k, (ty, off, sz)) in [(1u32, 0, dynamic_at + 0x1000), (2, dynamic_at, dynamic.len() as u64)].into_iter().enumerate() {
            let h = 64 + k * 56;
            head[h..h + 4].copy_from_slice(&ty.to_le_bytes());
            head[h + 8..h + 16].copy_from_slice(&off.to_le_bytes());
            head[h + 16..h + 24].copy_from_slice(&off.to_le_bytes());
            head[h + 32..h + 40].copy_from_slice(&sz.to_le_bytes());
        }
        let path = std::env::temp_dir().join(format!("rf-elf-table-{}", std::process::id()));
        {
            use std::io::Write;
            let mut f = std::fs::File::create(&path).unwrap();
            f.set_len(dynamic_at + 0x1000).unwrap();
            let strings = names.iter().copied().chain([(far + 0x1_0000, "libbig.so.1")]).map(|(at, n)| (table + at, n.as_bytes()));
            for (at, bytes) in strings.chain([(0, &head[..]), (dynamic_at, &dynamic[..])]) {
                f.seek(SeekFrom::Start(at)).unwrap();
                f.write_all(bytes).unwrap();
            }
        }
        let i = info(&path);
        let _ = std::fs::remove_file(&path);
        let i = i.unwrap();
        assert_eq!(i.needed, names.map(|(_, n)| n));
        assert_eq!(i.soname.as_deref(), Some("libbig.so.1"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn reads_a_real_program_and_leaves_other_files_alone() {
        let exe = std::env::current_exe().unwrap();
        assert!(is_elf(&exe));
        let i = info(&exe).unwrap();
        assert_eq!(i.bits, if cfg!(target_pointer_width = "64") { 64 } else { 32 });
        assert_eq!(i.little_endian, cfg!(target_endian = "little"));
        if cfg!(target_arch = "x86_64") {
            assert_eq!(i.machine, "x86-64");
        } else if cfg!(target_arch = "aarch64") {
            assert_eq!(i.machine, "AArch64");
        }
        // (a text file, and a file that is not there)
        let text = std::env::temp_dir().join(format!("rf-elf-{}.txt", std::process::id()));
        std::fs::write(&text, "not a program").unwrap();
        assert!(!is_elf(&text));
        assert!(info(&text).is_none());
        let _ = std::fs::remove_file(&text);
        assert!(!is_elf(&text));
    }
}
