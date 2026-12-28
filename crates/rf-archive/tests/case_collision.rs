//! Extraction preflight for archive entries whose names collide on the destination (issue 5103).

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use rf_archive::{
    CaseConflict, CollisionChoice, ExtractStats, Options, Place, Taken, extract,
    extract_asking_planned,
};

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("rf-case-collision-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

/// Every file below `root`, relative (`/`-separated), with its bytes; directories are included.
fn tree(root: &Path) -> Vec<(String, Option<Vec<u8>>)> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, Option<Vec<u8>>)>) {
        if let Ok(read) = fs::read_dir(dir) {
            for e in read.flatten() {
                let p = e.path();
                let rel = p
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                if p.is_dir() {
                    out.push((format!("{rel}/"), None));
                    walk(root, &p, out);
                } else {
                    out.push((rel, Some(fs::read(&p).unwrap())));
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn files(root: &Path) -> Vec<(String, Vec<u8>)> {
    tree(root)
        .into_iter()
        .filter_map(|(p, b)| b.map(|b| (p, b)))
        .collect()
}

fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
    let mut zw = zip::ZipWriter::new(File::create(path).unwrap());
    let o = zip::write::SimpleFileOptions::default();
    for (name, data) in entries {
        if name.ends_with('/') {
            zw.add_directory(*name, o).unwrap();
        } else {
            zw.start_file(*name, o).unwrap();
            zw.write_all(data).unwrap();
        }
    }
    zw.finish().unwrap();
}

fn planned(
    zip: &Path,
    dest: &Path,
    choice: Option<CollisionChoice>,
) -> (
    anyhow::Result<(ExtractStats, PathBuf)>,
    Vec<CaseConflict>,
    usize,
) {
    let mut seen = Vec::new();
    let mut asked = 0usize;
    let mut resolve = |found: &[CaseConflict]| -> Option<CollisionChoice> {
        asked += 1;
        seen = found.to_vec();
        choice
    };
    let mut ask = |found: &[rf_archive::Clash]| Some(vec![Taken::KeepBoth; found.len()]);
    let res = extract_asking_planned(
        zip,
        dest,
        Place::Folder,
        &Options::default(),
        &mut ask,
        &mut resolve,
        &mut |_| {},
        &|| false,
    );
    (res, seen, asked)
}

/// Whether the disk of the tests takes names that differ only in case for one, as `rf-archive`'s preflight sees it
/// (issue 5103). It is tried and not told from the system: a Mac's disk does unless it was formatted case-sensitive.
fn folds_case() -> bool {
    static FOLDS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FOLDS.get_or_init(|| {
        let d = tmp("probe");
        fs::write(d.join("name"), b"").unwrap();
        let folds = d.join("NAME").exists();
        let _ = fs::remove_dir_all(&d);
        folds
    })
}

/// Both names came out: on a case-folding destination one spelling is kept as the archive wrote
/// it and the other gets a number (the parallel decoder decides which one first); on a
/// case-sensitive destination both keep their archive spelling and neither is numbered.
fn assert_kept_both(got: &[(String, Vec<u8>)], renamed: u64) {
    assert_eq!(got.len(), 2, "{got:?}");
    let mut contents: Vec<&[u8]> = got.iter().map(|(_, b)| b.as_slice()).collect();
    contents.sort();
    assert_eq!(
        contents,
        [&b"FIRST"[..], &b"SECOND"[..]],
        "no entry is lost: {got:?}"
    );
    let names: Vec<&str> = got.iter().map(|(p, _)| p.as_str()).collect();
    if folds_case() {
        assert_eq!(renamed, 1, "one of the two keeps the bare name: {names:?}");
        let bare: Vec<&str> = names
            .iter()
            .copied()
            .filter(|p| !p.contains(" (2)"))
            .collect();
        let numbered: Vec<&str> = names
            .iter()
            .copied()
            .filter(|p| p.contains(" (2)"))
            .collect();
        assert_eq!(bare.len(), 1, "{names:?}");
        assert!(
            matches!(bare[0], "icons/appimage.ico" | "icons/Appimage.ico"),
            "{names:?}"
        );
        assert_eq!(numbered.len(), 1, "{names:?}");
        assert!(
            matches!(
                numbered[0],
                "icons/appimage (2).ico" | "icons/Appimage (2).ico"
            ),
            "{names:?}"
        );
    } else {
        assert_eq!(
            renamed, 0,
            "no clash on a case-sensitive destination: {names:?}"
        );
        let mut names = names;
        names.sort();
        assert_eq!(
            names,
            ["icons/Appimage.ico", "icons/appimage.ico"],
            "{got:?}"
        );
    }
}

#[test]
fn plain_extraction_still_keeps_both_entries_the_old_way() {
    let base = tmp("plain");
    let zip = base.join("case.zip");
    write_zip(
        &zip,
        &[
            ("icons/appimage.ico", b"FIRST"),
            ("icons/Appimage.ico", b"SECOND"),
        ],
    );
    let out = base.join("out");
    let st = extract(&zip, &out, &mut |_| {}, &|| false).unwrap();
    assert_eq!((st.files, st.skipped), (2, 0));
    assert_eq!(st.renamed, u64::from(folds_case()));
    let got = files(&out);
    assert_eq!(got.len(), 2, "{got:?}");
    let mut contents: Vec<Vec<u8>> = got.into_iter().map(|(_, b)| b).collect();
    contents.sort();
    assert_eq!(
        contents,
        [b"FIRST".to_vec(), b"SECOND".to_vec()],
        "no entry is lost"
    );
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn case_only_zip_entries_are_asked_about_before_anything_is_written() {
    for (choice, want, bytes) in [
        (
            CollisionChoice::KeepFirst,
            vec![("icons/appimage.ico".to_string(), b"FIRST".to_vec())],
            5,
        ),
        (
            CollisionChoice::KeepLast,
            vec![("icons/Appimage.ico".to_string(), b"SECOND".to_vec())],
            6,
        ),
    ] {
        let base = tmp("case-choice");
        let zip = base.join("case.zip");
        write_zip(
            &zip,
            &[
                ("icons/appimage.ico", b"FIRST"),
                ("icons/Appimage.ico", b"SECOND"),
            ],
        );
        let out = base.join("out");
        let (res, seen, asked) = planned(&zip, &out, Some(choice));
        let (st, result) = res.unwrap();
        assert_eq!(result, out);
        if folds_case() {
            assert_eq!(asked, 1, "asked once for the whole archive");
            assert_eq!(seen.len(), 1);
            assert_eq!(seen[0].entries.len(), 2);
            assert!(
                seen[0]
                    .entries
                    .iter()
                    .any(|e| e.path == "icons/appimage.ico")
            );
            assert!(
                seen[0]
                    .entries
                    .iter()
                    .any(|e| e.path == "icons/Appimage.ico")
            );
            assert_eq!(files(&out), want, "{choice:?}");
            assert_eq!(
                (st.files, st.bytes, st.renamed),
                (1, bytes, 0),
                "{choice:?}"
            );
        } else {
            // No case-folded clash here, so the question is not asked and the choice changes nothing.
            assert_eq!(
                (asked, seen.len(), st.files, st.bytes, st.renamed),
                (0, 0, 2, 11, 0),
                "{choice:?}"
            );
            let got = files(&out);
            let mut names: Vec<&str> = got.iter().map(|(p, _)| p.as_str()).collect();
            names.sort();
            assert_eq!(
                names,
                ["icons/Appimage.ico", "icons/appimage.ico"],
                "{choice:?}"
            );
            let mut contents: Vec<Vec<u8>> = got.into_iter().map(|(_, b)| b).collect();
            contents.sort();
            assert_eq!(
                contents,
                [b"FIRST".to_vec(), b"SECOND".to_vec()],
                "{choice:?}"
            );
        }
        let _ = fs::remove_dir_all(&base);
    }
}

#[test]
fn keep_both_asks_and_keeps_both_entries() {
    // The ZIP decoder writes members in parallel. On a case-folding destination either member can
    // reach its destination name first, so which spelling keeps the bare name varies by scheduling;
    // the second uses `(2)` in its own spelling. Both contents must survive every time.
    for round in 0..5 {
        let base = tmp(&format!("both-{round}"));
        let zip = base.join("case.zip");
        write_zip(
            &zip,
            &[
                ("icons/appimage.ico", b"FIRST"),
                ("icons/Appimage.ico", b"SECOND"),
            ],
        );
        let out = base.join("out");
        let (res, seen, asked) = planned(&zip, &out, Some(CollisionChoice::KeepBoth));
        let (st, _) = res.unwrap();
        assert_eq!(
            (st.files, st.renamed),
            if folds_case() { (2, 1) } else { (2, 0) },
            "round {round}"
        );
        assert_eq!(
            (asked, seen.len()),
            if folds_case() { (1, 1) } else { (0, 0) },
            "round {round}"
        );
        if folds_case() {
            assert_eq!(seen[0].entries.len(), 2, "round {round}");
        }
        assert_kept_both(&files(&out), st.renamed);
        let _ = fs::remove_dir_all(&base);
    }
}

#[test]
fn cancelling_the_name_question_writes_nothing() {
    let base = tmp("cancel");
    let zip = base.join("case.zip");
    write_zip(
        &zip,
        &[
            ("icons/appimage.ico", b"FIRST"),
            ("icons/Appimage.ico", b"SECOND"),
        ],
    );
    let out = base.join("out");
    let (res, seen, asked) = planned(&zip, &out, None);
    if folds_case() {
        let err = res.unwrap_err();
        assert!(
            err.downcast_ref::<rf_archive::Cancelled>().is_some(),
            "{err:#}"
        );
        assert_eq!(asked, 1);
        assert_eq!(seen.len(), 1);
        assert!(!out.exists() || tree(&out).is_empty(), "{:?}", tree(&out));
    } else {
        // No clash, no question: the same `None` answer cannot cancel an extraction that never asked.
        let (st, _) = res.unwrap();
        assert_eq!((asked, seen.len(), st.files, st.renamed), (0, 0, 2, 0));
        assert_kept_both(&files(&out), st.renamed);
    }
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn file_against_folder_in_an_archive_keeps_both_or_the_chosen_side() {
    for (choice, want) in [
        (
            CollisionChoice::KeepBoth,
            if folds_case() {
                vec![
                    ("icons/Appimage (2).ico".to_string(), b"FILE".to_vec()),
                    ("icons/appimage.ico/x.txt".to_string(), b"CHILD".to_vec()),
                ]
            } else {
                vec![]
            },
        ),
        (
            CollisionChoice::KeepFirst,
            vec![("icons/Appimage.ico".to_string(), b"FILE".to_vec())],
        ),
        (
            CollisionChoice::KeepLast,
            vec![("icons/appimage.ico/x.txt".to_string(), b"CHILD".to_vec())],
        ),
    ] {
        let base = tmp("file-folder");
        let zip = base.join("case.zip");
        write_zip(
            &zip,
            &[
                ("icons/Appimage.ico", b"FILE"),
                ("icons/appimage.ico/", b""),
                ("icons/appimage.ico/x.txt", b"CHILD"),
            ],
        );
        let out = base.join("out");
        let (res, seen, asked) = planned(&zip, &out, Some(choice));
        let (st, _) = res.unwrap();
        if folds_case() {
            assert_eq!(asked, 1);
            assert_eq!(seen.len(), 1, "{seen:?}");
            assert_eq!(files(&out), want, "{choice:?}");
            if choice == CollisionChoice::KeepBoth {
                assert_eq!((st.files, st.renamed), (2, 1), "the file yields the bare name to the folder");
                assert!(out.join("icons/appimage.ico").is_dir());
            } else {
                assert_eq!(st.files, 1, "{choice:?}");
            }
        } else {
            // A file and a differently-cased folder coexist on a case-sensitive destination:
            // both are extracted, nothing is numbered and there is no question to ask.
            assert_eq!(
                (asked, seen.len(), st.files, st.renamed),
                (0, 0, 2, 0),
                "{choice:?}"
            );
            assert_eq!(
                files(&out),
                vec![
                    ("icons/Appimage.ico".to_string(), b"FILE".to_vec()),
                    ("icons/appimage.ico/x.txt".to_string(), b"CHILD".to_vec()),
                ],
                "{choice:?}"
            );
        }
        let _ = fs::remove_dir_all(&base);
    }
}

#[test]
fn keep_both_renames_the_file_when_a_file_and_folder_have_the_same_name() {
    // Same spelling, so this is a file/folder collision on every destination: the folder keeps
    // `icons/appimage.ico`, the file receives `icons/appimage (2).ico`, and the child stays
    // under the folder. Neither the file nor the child overwrites or blocks the other.
    let base = tmp("exact-file-folder");
    let zip = base.join("case.zip");
    write_zip(
        &zip,
        &[
            ("icons/appimage.ico", b"FILE"),
            ("icons/appimage.ico/", b""),
            ("icons/appimage.ico/x.txt", b"CHILD"),
        ],
    );
    let out = base.join("out");
    let (res, seen, asked) = planned(&zip, &out, Some(CollisionChoice::KeepBoth));
    let (st, _) = res.unwrap();
    assert_eq!((asked, seen.len()), (1, 1), "{seen:?}");
    assert_eq!(
        files(&out),
        vec![
            ("icons/appimage (2).ico".to_string(), b"FILE".to_vec()),
            ("icons/appimage.ico/x.txt".to_string(), b"CHILD".to_vec()),
        ]
    );
    assert_eq!((st.files, st.renamed), (2, 1));
    assert!(out.join("icons/appimage.ico").is_dir());
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn implicit_folder_from_a_child_is_compared_with_a_file() {
    for (entries, choice, want) in [
        (
            vec![("foo", &b"OUTER"[..]), ("foo/bar.txt", &b"INNER"[..])],
            CollisionChoice::KeepFirst,
            vec![("foo".to_string(), b"OUTER".to_vec())],
        ),
        (
            vec![("foo/bar.txt", &b"INNER"[..]), ("foo", &b"OUTER"[..])],
            CollisionChoice::KeepFirst,
            vec![("foo/bar.txt".to_string(), b"INNER".to_vec())],
        ),
        (
            vec![("foo", &b"OUTER"[..]), ("foo/bar.txt", &b"INNER"[..])],
            CollisionChoice::KeepLast,
            vec![("foo/bar.txt".to_string(), b"INNER".to_vec())],
        ),
    ] {
        let base = tmp("implicit-folder");
        let zip = base.join("case.zip");
        write_zip(&zip, &entries);
        let out = base.join("out");
        let (res, seen, asked) = planned(&zip, &out, Some(choice));
        res.unwrap();
        assert_eq!(asked, 1, "{entries:?} {choice:?}");
        assert!(seen.iter().any(|c| c.name == "foo"), "{seen:?}");
        assert_eq!(files(&out), want, "{entries:?} {choice:?}");
        let _ = fs::remove_dir_all(&base);
    }
}

#[test]
fn unique_archive_does_not_ask_and_extracts_everything() {
    let base = tmp("unique");
    let zip = base.join("unique.zip");
    write_zip(
        &zip,
        &[("a.txt", b"A"), ("sub/B.txt", b"B"), ("Sub/c.txt", b"C")],
    );
    let out = base.join("out");
    let (res, seen, asked) = planned(&zip, &out, Some(CollisionChoice::KeepLast));
    let (st, _) = res.unwrap();
    assert_eq!((asked, seen.len(), st.files, st.renamed), (0, 0, 3, 0));
    let got = files(&out);
    assert_eq!(got.len(), 3, "{got:?}");
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn link_entries_are_extracted_when_supported_and_counted_when_skipped() {
    let base = tmp("links");
    let zip = base.join("links.zip");
    {
        let mut zw = zip::ZipWriter::new(File::create(&zip).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        zw.add_symlink("link", "target.txt", o).unwrap();
        zw.start_file("target.txt", o).unwrap();
        zw.write_all(b"DATA").unwrap();
        zw.finish().unwrap();
    }
    let listed = rf_archive::list(&zip).unwrap();
    let link = listed
        .iter()
        .find(|e| e.path == "link")
        .expect("link listed");
    assert!(
        link.is_link,
        "the listing identifies the link entry: {listed:?}"
    );

    let out = base.join("out");
    let (res, seen, asked) = planned(&zip, &out, Some(CollisionChoice::KeepFirst));
    let (st, _) = res.unwrap();
    assert_eq!((asked, seen.len()), (0, 0));
    if cfg!(windows) {
        assert_eq!((st.files, st.skipped), (1, 1));
        assert_eq!(files(&out), [("target.txt".to_string(), b"DATA".to_vec())]);
        assert!(!out.join("link").exists(), "a link is not written as a regular file");
    } else {
        assert_eq!((st.files, st.skipped), (2, 0));
        assert_eq!(fs::read_link(out.join("link")).unwrap(), std::path::Path::new("target.txt"));
        assert_eq!(fs::read(out.join("link")).unwrap(), b"DATA");
        assert_eq!(fs::symlink_metadata(out.join("link")).unwrap().file_type().is_symlink(), true);
    }
    let _ = fs::remove_dir_all(&base);
}

/// Dragging out of an archive, the Mac app and the add-ons unpack without a question: the file took the folder's name first,
/// and the extraction ended with "File exists" at the folder.
///
/// A small file is written by a pool, often after the folder is there; a big one is always written first.
#[test]
fn plain_extraction_gives_a_file_that_meets_a_folder_a_number() {
    let big = vec![7u8; 9 << 20];
    for (tag, data) in [("small", &b"FILE"[..]), ("big", &big[..])] {
        let base = tmp(&format!("plain-file-dir-{tag}"));
        let zip = base.join("a.zip");
        write_zip(
            &zip,
            &[
                ("icons/Appimage.ico", data),
                ("icons/appimage.ico/", b""),
                ("icons/appimage.ico/x.txt", b"CHILD"),
            ],
        );
        let out = base.join("out");
        let st = extract(&zip, &out, &mut |_| {}, &|| false).unwrap_or_else(|e| panic!("{tag}: {e:#}"));
        let file = if folds_case() { "icons/Appimage (2).ico" } else { "icons/Appimage.ico" };
        let sizes: Vec<(String, usize)> = files(&out).into_iter().map(|(n, b)| (n, b.len())).collect();
        assert_eq!(sizes, [(file.to_string(), data.len()), ("icons/appimage.ico/x.txt".to_string(), 5)], "{tag}");
        assert_eq!((st.files, st.renamed), (2, u64::from(folds_case())), "{tag}");
        let _ = fs::remove_dir_all(&base);
    }
}
