use std::collections::{BTreeMap, HashSet};
use super::data::Emoji;

// Joiners and presentation selectors control shaping without needing a glyph.
fn characters(sequence: &str) -> impl Iterator<Item = char> + '_ {
    sequence.chars().filter(|&c| !matches!(c, '\u{200d}' | '\u{fe0f}'))
}

// One early addition from a newer release is not evidence for its whole set
// of ligatures. Releases made entirely of sequences have no probe of their own.
fn cutoff(samples: impl Iterator<Item = (u8, bool)>) -> u8 {
    let mut versions = BTreeMap::new();
    for (version, mapped) in samples {
        *versions.entry(version).or_insert(true) &= mapped;
    }
    versions.into_iter().rev().find(|&(_, complete)| complete).map_or(0, |(v, _)| v)
}

pub(super) fn filter(entries: &mut [Emoji], mapped: &HashSet<char>) {
    let limit = cutoff(entries.iter().filter_map(|entry| {
        let mut chars = characters(&entry.sequence);
        let first = chars.next()?;
        chars.next().is_none().then(|| (entry.version, mapped.contains(&first)))
    }));
    for entry in entries {
        // Segoe UI Emoji has the regional indicator letters and no flag made of them, so a flag showed as two letters
        // (Discord, 2026-12-24). Windows' own panel leaves the flags out too.
        let flag = entry.sequence.starts_with(|c| ('\u{1f1e6}'..='\u{1f1ff}').contains(&c));
        entry.supported = !flag && entry.version <= limit && characters(&entry.sequence).all(|c| mapped.contains(&c));
    }
}

pub(super) fn detect(entries: &mut [Emoji]) {
    #[cfg(windows)]
    let mapped = rf_win::emoji::mapped(entries.iter().flat_map(|e| characters(&e.sequence)));
    #[cfg(not(windows))]
    let mapped = None;
    if let Some(mapped) = mapped {
        filter(entries, &mapped);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_complete_release_wins_even_when_the_list_is_out_of_order() {
        let samples = [(150, true), (6, false), (140, true), (150, false), (140, true)];
        assert_eq!(cutoff(samples.into_iter()), 140);
        assert_eq!(cutoff(samples.into_iter().rev()), 140);
        assert_eq!(cutoff([(6, false)].into_iter()), 0);
    }

    #[test]
    fn a_sequence_needs_both_its_release_and_its_components() {
        let mut entries = [
            ("❤️", 6), ("🔥", 6), ("❤️‍🔥", 131), ("🫠", 140),
            ("👋", 6), ("👋🏻", 10), ("😀", 10), ("🇹🇷", 6),
        ].map(|(sequence, version)| Emoji {
            sequence: sequence.into(), version, supported: true, group: 0, subgroup: 0, family: 0,
        });
        let mut mapped = "❤🔥👋😀🇹".chars().collect();
        filter(&mut entries, &mapped);
        assert_eq!(entries.each_ref().map(|e| e.supported), [true, true, false, false, true, false, true, false], "a flag is two letters in Windows' font");
        mapped.extend("🫠🏻🇷".chars());
        filter(&mut entries, &mapped);
        assert!(entries.iter().all(|e| e.supported == (&*e.sequence != "🇹🇷")));
    }
}
