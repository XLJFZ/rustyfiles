// Property tests: a rule that must hold for every input, tried on a few hundred generated ones. The example tests next to the code
// pin the cases someone thought of; these look for the ones nobody did.

use proptest::prelude::*;
use rf_core::format::duration;
use rf_core::rename::tidy_name;
use rf_core::sort::natural_cmp;
use rf_core::sortkeys::path_cmp;
use std::cmp::Ordering;

// Names made of the characters that matter (the forbidden ones, spaces, dots, digits, letters, a non-ASCII one), so the generator
// hits them far more often than a plain `any::<String>()` would.
fn namey() -> impl Strategy<Value = String> {
    proptest::string::string_regex("[ab01 9.:/\\\\|*?<>\"\\-_Zİ\\x01]{0,24}").unwrap()
}

proptest! {
    // Guards issue 370: a name that tidy_name gives back must be one Windows accepts for a rename: none of `\ / : * ? " < > |`,
    // no control character, no space or dot at the end, no space at the start. A run of two spaces only where one was typed (issue 6318).
    #[test]
    fn tidy_name_gives_a_name_windows_accepts(s in namey()) {
        let t = tidy_name(&s);
        prop_assert!(!t.chars().any(|c| "\\/:*?\"<>|".contains(c) || (c as u32) < 0x20), "{t:?}");
        prop_assert!(!t.ends_with(' ') && !t.ends_with('.') && !t.starts_with(' '), "{t:?}");
        prop_assert!(s.contains("  ") || !t.contains("  "), "{t:?}");
    }

    // Guards the live rename box: tidying a name that was already tidied must not change it again, or the text would
    // jump under the cursor on every keystroke.
    #[test]
    fn tidy_name_is_idempotent(s in namey()) {
        let once = tidy_name(&s);
        prop_assert_eq!(tidy_name(&once), once);
    }

    // Guards the file list's sort: natural_cmp must be a total order (a sort that is handed an inconsistent one may panic or
    // leave rows in an order that changes between frames). Antisymmetry, then transitivity.
    #[test]
    fn natural_cmp_is_a_total_order(a in namey(), b in namey(), c in namey()) {
        prop_assert_eq!(natural_cmp(&a, &a), Ordering::Equal);
        prop_assert_eq!(natural_cmp(&a, &b), natural_cmp(&b, &a).reverse());
        if natural_cmp(&a, &b) != Ordering::Greater && natural_cmp(&b, &c) != Ordering::Greater {
            prop_assert!(natural_cmp(&a, &c) != Ordering::Greater, "{a:?} {b:?} {c:?}");
        }
    }

    // Guards the Path sort and its ranks: folder paths compare as a total order, whatever slashes they are written with.
    #[test]
    fn path_cmp_is_a_total_order(a in namey(), b in namey(), c in namey()) {
        prop_assert_eq!(path_cmp(&a, &b), path_cmp(&b, &a).reverse());
        if path_cmp(&a, &b) != Ordering::Greater && path_cmp(&b, &c) != Ordering::Greater {
            prop_assert!(path_cmp(&a, &c) != Ordering::Greater, "{a:?} {b:?} {c:?}");
        }
    }

    // Guards the player clock shown in the list: "h:mm:ss" / "m:ss" reads back as the seconds it was made from, for any
    // number of seconds (hours go past 24 and do not roll over).
    #[test]
    fn duration_reads_back_as_its_seconds(secs in any::<u64>()) {
        let s = duration(secs);
        let parts: Vec<u64> = s.split(':').map(|p| p.parse().unwrap()).collect();
        let back = parts.iter().fold(0u64, |acc, p| acc * 60 + p);
        prop_assert_eq!(back, secs, "{}", s);
    }
}
