//! The add-on's one line. No disk or program lookup here, even when the notice names a file.
//! See notes/design/2026-12-23-hyperisland-addon-notices.md.

use std::path::{Component, Path, Prefix};

use super::{Kind, duration_ms};

pub(super) const LINE_LIMIT: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Check,
    Copy,
    Image,
    Video,
    Download,
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub v: u32,
    pub app: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub icon: Icon,
    pub open: Option<String>,
    pub actions: Vec<Action>,
    pub ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verb {
    Open,
    Copy,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action {
    pub label: String,
    destination: Destination,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Destination {
    Show(String),
    Run(Verb, String),
}

#[derive(serde::Deserialize)]
struct Line {
    v: u32,
    app: String,
    title: String,
    #[serde(default)]
    subtitle: String,
    #[serde(default)]
    icon: String,
    #[serde(default)]
    open: String,
    #[serde(default = "default_ms")]
    ms: i128,
}

fn default_ms() -> i128 {
    duration_ms(Kind::AddOn).into()
}

fn clean(mut s: String) -> String {
    s.retain(|c| !c.is_control());
    s
}

fn words(s: String, limit: usize) -> Option<String> {
    let clean = clean(s);
    let s = clean.trim();
    if s.is_empty() {
        return None;
    }
    let mut text: String = s.chars().take(limit).collect();
    if text.len() < s.len() {
        text.pop();
        text.push('…');
    }
    Some(text)
}

impl Action {
    fn parse(value: &serde_json::Value, app: &str) -> Option<Self> {
        let label = words(value.get("label")?.as_str()?.to_owned(), 24)?;
        let target = value.get("target")?.as_str()?;
        if target.chars().any(char::is_control) {
            return None;
        }
        let verb = match value.get("verb") {
            None => None,
            Some(v) => Some(match v.as_str()? {
                "open" => Verb::Open,
                "copy" => Verb::Copy,
                _ => return None,
            }),
        };
        let destination = match value.get("kind")?.as_str()? {
            "show" if selectable(Path::new(target)) => Destination::Show(target.to_owned()),
            "run" if sender_address(app, target) => Destination::Run(verb?, target.to_owned()),
            _ => return None,
        };
        Some(Self { label, destination })
    }

    pub fn target(&self, app: &str, file_or_folder: impl FnOnce(&Path) -> bool, installed: impl FnOnce(&str) -> bool) -> Option<Target<'_>> {
        match &self.destination {
            Destination::Show(path) => {
                let path = Path::new(path);
                file_or_folder(path).then_some(Target::Select(path))
            }
            Destination::Run(verb, address) => {
                (sender_address(app, address) && installed(app)).then_some(Target::Address(*verb, address))
            }
        }
    }
}

pub fn parse(line: &[u8]) -> Option<Notice> {
    if line.len() > LINE_LIMIT {
        return None;
    }
    let json = std::str::from_utf8(line.strip_suffix(b"\n")?).ok()?;
    // Serde can also fill a struct from a positional array. Only named fields are allowed.
    if json.contains('\n') || !json.trim_start().starts_with('{') {
        return None;
    }
    let Line { v, app, title, subtitle, icon, open, ms } = serde_json::from_str(json).ok()?;
    if !matches!(v, 1 | 2) || !(1..=32).contains(&app.len()) || !app.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') {
        return None;
    }
    // In v1 even a non-array "actions" was an unknown field. In v2 only the array itself
    // belongs to the envelope, so a malformed entry cannot take its neighbour down with it.
    let actions = if v == 2 {
        #[derive(serde::Deserialize)]
        struct Buttons {
            #[serde(default)]
            actions: Vec<serde_json::Value>,
        }
        let buttons: Buttons = serde_json::from_str(json).ok()?;
        buttons.actions.iter().take(2).filter_map(|a| Action::parse(a, &app)).collect()
    } else {
        Vec::new()
    };
    let icon = match clean(icon).as_str() {
        "check" => Icon::Check,
        "copy" => Icon::Copy,
        "image" => Icon::Image,
        "video" => Icon::Video,
        "download" => Icon::Download,
        "warning" => Icon::Warning,
        "error" => Icon::Error,
        _ => Icon::Info,
    };
    let open = clean(open);
    Some(Notice {
        v,
        app,
        title: words(title, 80)?,
        subtitle: words(subtitle, 120),
        icon,
        open: (!open.is_empty()).then_some(open),
        actions,
        ms: ms.clamp(1500, 8000) as u64,
    })
}

/// The decision for a click. Only a file or directory may be selected, and only the installed
/// program for this id may receive an address. Both facts must be checked afresh at click time.
#[derive(Debug, PartialEq, Eq)]
pub enum Target<'a> {
    Select(&'a Path),
    Address(Verb, &'a str),
}

fn selectable(path: &Path) -> bool {
    // Windows also calls device names and named pipes absolute. Neither is a folder entry.
    let Some(Component::Prefix(prefix)) = path.components().next() else { return false };
    match prefix.kind() {
        Prefix::Disk(_) | Prefix::VerbatimDisk(_) => {}
        Prefix::UNC(_, _) | Prefix::VerbatimUNC(_, _) if path.file_name().is_some() => {}
        _ => return false,
    }
    // A data stream has no row of its own.
    path.is_absolute() && !path.components().any(|c| matches!(c, Component::Normal(s) if s.to_string_lossy().contains(':')))
}

fn sender_address(app: &str, value: &str) -> bool {
    !Path::new(value).is_absolute() && value.split_once(':').is_some_and(|(scheme, _)| scheme == app)
}

impl Notice {
    pub fn target(&self, file_or_folder: impl FnOnce(&Path) -> bool, installed: impl FnOnce(&str) -> bool) -> Option<Target<'_>> {
        let value = self.open.as_deref()?;
        let path = Path::new(value);
        if path.is_absolute() {
            return (selectable(path) && file_or_folder(path)).then_some(Target::Select(path));
        }
        (sender_address(&self.app, value) && installed(&self.app)).then_some(Target::Address(Verb::Open, value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dock::hyperisland::{Activity, Form, Island};
    use serde_json::{Value, json};

    fn read(json: &str) -> Option<Notice> {
        parse(format!("{json}\n").as_bytes())
    }

    fn snip(actions: Value) -> Notice {
        read(&json!({"v":2, "app":"hypersnip", "title":"Saved", "actions":actions}).to_string()).unwrap()
    }

    fn copy() -> Value {
        json!({"kind":"run", "verb":"copy", "target":"hypersnip:42", "label":"Copy"})
    }

    fn show() -> Value {
        json!({"kind":"show", "target":r"C:\snips\demo.exe", "label":"Show in folder"})
    }

    #[test]
    fn only_v2_reads_buttons_and_only_the_first_two_slots() {
        for actions in [json!([copy()]), json!("future")] {
            let n = read(&json!({"v":1, "app":"hypersnip", "title":"ok", "actions":actions}).to_string()).unwrap();
            assert!(n.actions.is_empty());
        }
        assert!(read(r#"{"v":2,"app":"x","title":"ok"}"#).unwrap().actions.is_empty());
        assert!(snip(json!([])).actions.is_empty());
        assert_eq!(snip(json!([copy()])).actions.len(), 1);
        let two = snip(json!([copy(), show()]));
        assert_eq!(two.actions.iter().map(|a| a.label.as_str()).collect::<Vec<_>>(), ["Copy", "Show in folder"]);
        assert_eq!(snip(json!([copy(), show(), copy()])), two);
        assert_eq!(snip(json!([false, copy(), show()])), snip(json!([copy()])));
    }

    #[test]
    fn button_labels_count_letters_including_the_ellipsis() {
        for (len, expected) in [(24, "ş".repeat(24)), (25, format!("{}…", "ş".repeat(23)))] {
            let mut a = copy();
            a["label"] = json!(format!(" \n{}\t\u{7f} ", "ş".repeat(len)));
            let n = snip(json!([a]));
            assert_eq!(n.actions[0].label, expected);
        }
    }

    #[test]
    fn a_bad_button_drops_alone_in_either_slot() {
        let good = snip(json!([copy()]));
        let check = |bad: Value| {
            assert_eq!(snip(json!([bad, copy()])), good, "{bad}");
            assert_eq!(snip(json!([copy(), bad])), good, "{bad}");
        };
        for bad in [json!(null), json!(42), json!(["Copy","run","hypersnip:42","copy"]), json!({})] {
            check(bad);
        }
        for field in ["kind", "label", "target", "verb"] {
            let mut bad = copy();
            bad.as_object_mut().unwrap().remove(field);
            check(bad);
        }
        for (field, value) in [
            ("kind", json!("exec")), ("label", json!(42)), ("label", json!(" \n\t ")),
            ("verb", json!("delete")), ("verb", json!("--copy")), ("verb", json!(null)),
            ("target", json!("other:42")), ("target", json!("hypersnip-other:42")),
            ("target", json!("hypersnip")), ("target", json!(r"C:\snips\demo.exe")),
        ] {
            let mut bad = copy();
            bad[field] = value;
            check(bad);
        }
        for target in ["", "demo.exe", r"C:demo.exe", r"\\.\pipe\demo", r"C:\x:stream", "hypersnip:42"] {
            let mut bad = show();
            bad["target"] = json!(target);
            check(bad);
        }
    }

    #[test]
    fn check_the_file_and_the_installed_sender_independently() {
        let n = snip(json!([copy(), show()]));
        let file = Path::new(r"C:\snips\demo.exe");
        let select = &n.actions[1];
        assert_eq!(select.target(&n.app, |p| p == file, |_| panic!()), Some(Target::Select(file)));
        assert_eq!(select.target(&n.app, |_| false, |_| panic!()), None);
        for (name, verb) in [("copy", Verb::Copy), ("open", Verb::Open)] {
            let mut run = copy();
            run["verb"] = json!(name);
            let n = snip(json!([run, show()]));
            let run = &n.actions[0];
            assert_eq!(run.target(&n.app, |_| panic!(), |id| id == "hypersnip"), Some(Target::Address(verb, "hypersnip:42")));
            assert_eq!(run.target(&n.app, |_| panic!(), |_| false), None);
            assert_eq!(run.target("other", |_| panic!(), |_| panic!()), None);
            for (exists, installed, label) in [(false, true, "Copy"), (true, false, "Show in folder")] {
                let mut actions = n.actions.clone();
                actions.retain(|a| a.target(&n.app, |_| exists, |_| installed).is_some());
                assert_eq!(actions.len(), 1);
                assert_eq!(actions[0].label, label);
            }
        }
    }

    #[test]
    fn late_buttons_keep_their_order_and_cannot_restore_a_dismissed_notice() {
        let mut island = Island::new();
        let mut n = snip(json!([copy(), show()]));
        let actions = std::mem::take(&mut n.actions);
        island.push(Activity::Brightness { level: 0.5 }, 0);
        island.push(Activity::AddOn(n.clone()), 10);
        assert!(island.add_notice_action(1, actions[1].clone()));
        assert!(island.add_notice_action(0, actions[0].clone()));
        n.actions = actions.clone();
        assert_eq!(island.compact(), Some(&Activity::AddOn(n)));
        island.dismiss_notice(100);
        assert_eq!(island.compact(), Some(&Activity::Brightness { level: 0.5 }));
        assert_eq!(island.next_deadline(), Some(1500));
        assert!(!island.add_notice_action(0, actions[0].clone()));
    }

    #[test]
    fn hover_only_holds_the_v2_notice_and_leaving_restarts_its_own_time() {
        let mut island = Island::new();
        island.push(Activity::Brightness { level: 0.5 }, 0);
        let mut n = snip(json!([copy()]));
        n.ms = 2200;
        island.push(Activity::AddOn(n), 10);
        island.hover_notice(true, 100);
        assert_eq!(island.next_deadline(), Some(1500));
        assert!(island.tick(5000));
        assert_eq!(island.form(), Form::Compact);
        assert_eq!(island.next_deadline(), Some(100 + super::super::MAX_HOVER_MS), "held, but not for ever");
        island.hover_notice(false, 6000);
        assert_eq!(island.next_deadline(), Some(8200));
        assert!(island.tick(8200));
        let v1 = read(r#"{"v":1,"app":"x","title":"ok"}"#).unwrap();
        island.push(Activity::AddOn(v1), 9000);
        island.hover_notice(true, 9100);
        assert_eq!(island.next_deadline(), Some(13000));
    }

    #[test]
    fn a_pointer_that_left_unheard_does_not_hold_the_notice_for_ever() {
        let mut island = Island::new();
        let mut n = snip(json!([copy()]));
        n.ms = 2000;
        island.push(Activity::AddOn(n), 0);
        island.hover_notice(true, 500);
        assert!(island.notice_hovered());
        // no "pointer out" ever comes: past the longest hold the notice runs its own time again, then goes
        let held = 500 + super::super::MAX_HOVER_MS;
        assert!(!island.tick(held - 1));
        island.tick(held);
        assert!(!island.notice_hovered());
        assert_eq!(island.next_deadline(), Some(held + 2000));
        assert!(island.tick(held + 2000));
        assert_eq!(island.compact(), None);
    }

    #[test]
    fn a_snip_and_the_defaults() {
        let n = read(r#"{"v":1,"app":"hypersnip","title":" GIF copied and saved ","subtitle":"file.gif","icon":"check","open":"C:\\file.gif","ms":5300,"future":[1]}"#).unwrap();
        assert_eq!(n, Notice {
            v: 1, actions: vec![],
            app: "hypersnip".into(), title: "GIF copied and saved".into(), subtitle: Some("file.gif".into()),
            icon: Icon::Check, open: Some(r"C:\file.gif".into()), ms: 5300,
        });
        let n = read(r#"{"v":1,"app":"test-2","title":"ok"}"#).unwrap();
        assert_eq!((n.ms, n.icon, n.subtitle, n.open), (4000, Icon::Info, None, None));
    }

    #[test]
    fn trim_strip_controls_and_count_letters_including_the_ellipsis() {
        let n = read(r#"{"v":1,"app":"x","title":" \nA\u0000B\t ","subtitle":"a\rb","icon":"new","open":"x:\u007f1","ms":-10}"#).unwrap();
        assert_eq!((n.title.as_str(), n.subtitle.as_deref(), n.open.as_deref(), n.icon, n.ms), ("AB", Some("ab"), Some("x:1"), Icon::Info, 1500));
        for extra in [0, 1] {
            let json = serde_json::json!({"v":1, "app":"x".repeat(32), "title":"ş".repeat(80 + extra), "subtitle":"🦀".repeat(120 + extra), "ms":9000});
            let n = read(&json.to_string()).unwrap();
            let sub = n.subtitle.unwrap();
            assert_eq!((n.title.chars().count(), sub.chars().count(), n.ms), (80, 120, 8000));
            assert_eq!((n.title.ends_with('…'), sub.ends_with('…')), (extra == 1, extra == 1));
        }
    }

    #[test]
    fn only_one_supported_line_with_an_id_and_words() {
        for bad in [
            r#"[1,"x","ok"]"#,
            r#"{"app":"x","title":"ok"}"#, r#"{"v":3,"app":"x","title":"ok"}"#,
            r#"{"v":2,"app":"x","title":"ok","actions":{}}"#,
            r#"{"v":1,"title":"ok"}"#, r#"{"v":1,"app":"x"}"#, r#"{"v":1,"app":"x","title":" \n "}"#,
            r#"{"v":1,"app":"x","title":"ok","ms":"4"}"#, r#"{"v":1,"app":"x","title":"ok","open":1}"#,
            r#"{"v":1,"app":"x","title":"ok","subtitle":[]}"#, r#"{"v":1,"app":"x","title":"ok","icon":false}"#,
        ] {
            assert!(read(bad).is_none(), "{bad}");
        }
        for app in ["", "Caps", "a.b", "a_b", "a b", "é", &"x".repeat(33)] {
            assert!(read(&serde_json::json!({"v":1, "app":app, "title":"ok"}).to_string()).is_none());
        }
        let json = r#"{"v":1,"app":"x","title":"ok"}"#;
        assert!(parse(json.as_bytes()).is_none());
        assert!(parse(b"\xff\n").is_none());
        assert!(read(&format!("{json}\n{json}")).is_none());
        assert!(read(&format!("{json:<4095}")).is_some());
        assert!(read(&format!("{json:<4096}")).is_none());
    }

    #[test]
    fn only_select_an_existing_path_or_address_the_installed_sender() {
        let mut n = read(r#"{"v":1,"app":"hypersnip","title":"ok"}"#).unwrap();
        let path = r"C:\snips\demo.exe";
        n.open = Some(path.into());
        assert_eq!(n.target(|p| p == Path::new(path), |_| false), Some(Target::Select(Path::new(path))));
        assert_eq!(n.target(|_| false, |_| true), None);
        n.open = Some("hypersnip:history".into());
        assert_eq!(n.target(|_| false, |id| id == "hypersnip"), Some(Target::Address(Verb::Open, "hypersnip:history")));
        assert_eq!(n.target(|_| true, |_| false), None);
        for other in ["other:history", "hypersnip-other:1", r"snips\demo.exe", r"C:demo.exe"] {
            n.open = Some(other.into());
            assert_eq!(n.target(|_| true, |_| true), None);
        }
    }

    #[test]
    fn drive_roots_and_items_in_shares_have_a_place_but_devices_and_share_roots_do_not() {
        let mut n = read(r#"{"v":1,"app":"hypersnip","title":"ok"}"#).unwrap();
        for path in [r"D:\", r"C:\snips\", r"\\host\share\file.cmd", r"\\?\C:\snips\file.gif"] {
            n.open = Some(path.into());
            assert_eq!(n.target(|_| true, |_| panic!()), Some(Target::Select(Path::new(path))));
        }
        for path in [r"\\host\share", r"\\host\share\", r"\\.\pipe\test", r"\\?\GLOBALROOT\Device\test", r"C:\a:stream"] {
            n.open = Some(path.into());
            assert_eq!(n.target(|_| panic!(), |_| panic!()), None);
        }
    }

    #[test]
    fn one_notice_at_a_time_and_its_own_time_again_after_expansion() {
        let mut island = Island::new();
        let mut n = read(r#"{"v":1,"app":"x","title":"a","ms":6250}"#).unwrap();
        island.push(Activity::AddOn(n.clone()), 0);
        n.title = "b".into();
        island.push(Activity::AddOn(n.clone()), 100);
        assert_eq!(island.compact(), Some(&Activity::AddOn(n.clone())));
        assert_eq!(island.next_deadline(), Some(6350));
        n.app = "y".into();
        island.push(Activity::AddOn(n), 200);
        assert_eq!(island.form(), Form::Compact);
        island.expand();
        island.collapse(9000);
        assert!(!island.tick(15249));
        assert!(island.tick(15250));
    }
}
