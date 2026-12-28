//! `[keybindings]`: the user's own shortcuts, keys → the command that has them, or the commands, when several were given the same
//! keys (issue 5006: the second one recorded took them from the first without a word; now both keep them, both rows turn red and
//! the user decides):
//!
//! ```toml
//! ctrl-k = "NewFolder"
//! f8 = ["CloseOtherTabs", "CloseAllTabs"]
//! ```
//!
//! The list is in the order recorded. A single command is written as a plain string, as before lists existed. A build from before
//! them cannot read a file with a list: it ignores the whole table (no custom shortcuts) but leaves it in the file.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Keybindings(BTreeMap<String, Vec<String>>);

/// "rustyfiles::NewFolder" and "NewFolder" are the same command (settings.toml may hold either).
fn short(action: &str) -> &str {
    action.strip_prefix("rustyfiles::").unwrap_or(action)
}

impl Keybindings {
    /// Gives `action` these keys, in place of any it had. Commands that already have them keep them.
    pub fn record(&mut self, keys: &str, action: &str) {
        self.remove(action);
        self.0.entry(keys.to_string()).or_default().push(action.to_string());
    }

    /// Takes away the command's own entry, leaving the others on the same keys.
    pub fn remove(&mut self, action: &str) {
        self.0.retain(|_, holders| {
            holders.retain(|a| short(a) != short(action));
            !holders.is_empty()
        });
    }

    pub fn keys_of(&self, action: &str) -> Option<&str> {
        self.pairs().find(|(_, a)| short(a) == short(action)).map(|(k, _)| k)
    }

    /// Every (keys, command); commands on the same keys come in the order recorded.
    pub fn pairs(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0.iter().flat_map(|(keys, holders)| holders.iter().map(move |a| (keys.as_str(), a.as_str())))
    }
}

impl Serialize for Keybindings {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        #[serde(untagged)]
        enum Holders<'a> {
            One(&'a str),
            Many(&'a [String]),
        }
        serializer.collect_map(self.0.iter().map(|(keys, holders)| match holders.as_slice() {
            [one] => (keys, Holders::One(one)),
            many => (keys, Holders::Many(many)),
        }))
    }
}

impl<'de> Deserialize<'de> for Keybindings {
    /// Entry by entry: one that cannot be read (a number, say, typed by hand) must not cost the other shortcuts.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let mut out = BTreeMap::new();
        for (keys, value) in BTreeMap::<String, toml::Value>::deserialize(deserializer)? {
            let values = match value {
                toml::Value::Array(list) => list,
                one => vec![one],
            };
            let mut holders = Vec::new();
            for value in values {
                match value {
                    toml::Value::String(action) => holders.push(action),
                    other => log::warn!("keybinding {keys:?}: ignoring {other}, not a command's name"),
                }
            }
            if !holders.is_empty() {
                out.insert(keys, holders);
            }
        }
        Ok(Keybindings(out))
    }
}

#[cfg(test)]
mod tests {
    use crate::Settings;

    fn read(text: &str) -> Settings {
        Settings::parse_lenient(text).unwrap()
    }

    fn pairs(s: &Settings) -> Vec<(&str, &str)> {
        s.keybindings.pairs().collect()
    }

    /// Issue 5006: the second command recorded on F8 took it from the first without a word.
    #[test]
    fn two_commands_recorded_on_the_same_keys_both_keep_them_the_later_one_last() {
        let mut s = Settings::default();
        s.keybindings.record("f8", "CloseOtherTabs");
        s.keybindings.record("f8", "CloseAllTabs");
        assert_eq!(pairs(&s), [("f8", "CloseOtherTabs"), ("f8", "CloseAllTabs")]);
        // the same keys again: no second entry, and now the most recent of the two
        s.keybindings.record("f8", "CloseOtherTabs");
        assert_eq!(pairs(&s), [("f8", "CloseAllTabs"), ("f8", "CloseOtherTabs")]);
    }

    #[test]
    fn re_recording_clearing_and_resetting_one_holder_leaves_the_other() {
        let mut both = Settings::default();
        both.keybindings.record("f8", "CloseOtherTabs");
        both.keybindings.record("f8", "CloseAllTabs");

        let mut s = both.clone();
        s.keybindings.record("f9", "CloseAllTabs");
        assert_eq!(pairs(&s), [("f8", "CloseOtherTabs"), ("f9", "CloseAllTabs")]);

        let mut s = both.clone();
        s.keybindings.record("none:CloseAllTabs", "CloseAllTabs");
        assert_eq!(pairs(&s), [("f8", "CloseOtherTabs"), ("none:CloseAllTabs", "CloseAllTabs")]);

        let mut s = both.clone();
        s.keybindings.remove("CloseAllTabs");
        assert_eq!(pairs(&s), [("f8", "CloseOtherTabs")]);
        // the one left is written as before shared keys existed
        assert!(toml::to_string_pretty(&s).unwrap().contains("[keybindings]\nf8 = \"CloseOtherTabs\"\n"));
    }

    #[test]
    fn recording_replaces_a_hand_written_prefixed_entry() {
        let mut s = read("[keybindings]\nf7 = \"rustyfiles::CloseAllTabs\"\nf8 = \"CloseOtherTabs\"\n");
        s.keybindings.record("f8", "CloseAllTabs");
        assert_eq!(pairs(&s), [("f8", "CloseOtherTabs"), ("f8", "CloseAllTabs")]);
    }

    #[test]
    fn a_single_holder_stays_a_plain_string_and_shared_keys_survive_a_round_trip() {
        let single = "[keybindings]\nctrl-k = \"rustyfiles::NewFolder\"\nf8 = \"CloseOtherTabs\"\n";
        let text = toml::to_string_pretty(&read(single)).unwrap();
        assert!(text.contains(single), "{text}");

        let mut s = read(single);
        s.keybindings.record("f8", "CloseAllTabs");
        let back = read(&toml::to_string_pretty(&s).unwrap());
        assert_eq!(pairs(&back), [("ctrl-k", "rustyfiles::NewFolder"), ("f8", "CloseOtherTabs"), ("f8", "CloseAllTabs")]);
        assert_eq!(back.keybindings, s.keybindings);
    }

    #[test]
    fn an_invalid_entry_does_not_lose_the_others() {
        let s = read("theme = \"dark\"\n[keybindings]\nf7 = 3\nf8 = [\"CloseOtherTabs\", 4]\nf9 = []\nf10 = \"NewFolder\"\n");
        assert_eq!(pairs(&s), [("f10", "NewFolder"), ("f8", "CloseOtherTabs")]);
        assert_eq!(s.theme, crate::ThemePref::Dark);
    }

    /// The entries this build cannot read are not its change, so a save leaves them in the file.
    #[test]
    fn a_save_keeps_an_entry_that_could_not_be_read() {
        let file: toml::Table = toml::from_str("[keybindings]\nf7 = 3\nf10 = \"NewFolder\"\n").unwrap();
        let mut s = read(&toml::to_string(&file).unwrap());
        let base = toml::Table::try_from(&s).unwrap();
        s.keybindings.record("f8", "CloseAllTabs");
        let mine = toml::Table::try_from(&s).unwrap();
        let merged = crate::merge::apply(file, &crate::merge::changes(&base, &mine));
        let keys = merged["keybindings"].as_table().unwrap();
        assert_eq!(keys["f7"], toml::Value::Integer(3));
        assert_eq!(keys["f8"].as_str(), Some("CloseAllTabs"));
    }
}
