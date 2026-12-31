//! Which pin a running program belongs to when several pins start the same program and only their arguments differ.
//!
//! WHY (issue 7732): AutoCAD and Advance Steel are both `acad.exe`, started with other arguments. Each process gives itself an
//! AppUserModelID, so their windows are grouped apart, but the shortcuts carry none. A pin made from one was then matched by its
//! program alone, which fits both groups, and the first of the two pins took the other product's windows.
//!
//! So the arguments a pin starts its program with are compared with the ones the running process was started with. That is only done
//! for pins that share a program, and only a match counts: a program opened with a document, or by another program, has arguments no
//! pin names, and is matched as before.
//!
//! Two products can also run without any id: then all their windows are one group, named after the program. Such a group is split by
//! what started each process before the pins are compared with it.
//!
//! The arguments of other programs can hold private things. They are compared here and not kept, logged or passed on.

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use super::model::{Launch, PinnedApp, pin_matches};
use crate::tasklist::Task;

/// What a pin starts, and the id of the running group that was started that way.
pub type Claims = Vec<(Launch, String)>;

/// The groups that were started by one of several pins of the same program. A group named after that program is split first when its
/// processes were started by different pins. Blocks (it asks the processes, and reads the shortcuts the first time): call off the
/// interface thread. Nearly always there is nothing to ask: no two pins share a program.
pub fn claims(pins: &[PinnedApp], groups: &mut Vec<(String, Vec<Task>)>) -> Claims {
    claims_with(pins, groups, pin_args, |pid| {
        let line = super::identity::command_line_of(pid)?;
        // (the first word is the program)
        Some(super::launch::split(&line).into_iter().skip(1).collect())
    })
}

/// The pins, each with the id of the group it started. [`super::model::merge`] then gives it those windows and no others.
pub fn with_ids<'a>(pins: Cow<'a, [PinnedApp]>, claims: &Claims) -> Cow<'a, [PinnedApp]> {
    if claims.is_empty() {
        return pins;
    }
    let mut pins = pins.into_owned();
    for p in pins.iter_mut().filter(|p| p.aumid.is_none()) {
        p.aumid = claims.iter().find(|(launch, _)| *launch == p.launch).map(|(_, id)| id.clone());
    }
    pins.into()
}

/// [`claims`] with the reading of a pin's and of a process's arguments given. Pure.
fn claims_with(
    pins: &[PinnedApp],
    groups: &mut Vec<(String, Vec<Task>)>,
    pin_args: impl Fn(&Launch) -> Option<Vec<String>>,
    process_args: impl Fn(u32) -> Option<Vec<String>>,
) -> Claims {
    let shares = |p: &PinnedApp| p.exe.is_some() && pins.iter().filter(|o| o.exe == p.exe).count() > 1;
    let sharing: Vec<&PinnedApp> = pins.iter().filter(|p| p.aumid.is_none() && shares(p)).collect();
    if sharing.is_empty() {
        return Vec::new();
    }
    // how many arguments a pin and a group have in common, the pin and the group
    let mut found: Vec<(usize, &Launch, &str)> = Vec::new();
    for (key, tasks) in groups.iter() {
        // (a group named after its program can hold windows of both pins: see `split_by_pin`; one with a pin of its own is not in question)
        let theirs: Vec<&&PinnedApp> = sharing.iter().filter(|p| p.exe.as_deref() != Some(key.as_str()) && pin_matches(p, key, tasks)).collect();
        if theirs.is_empty() || pins.iter().any(|p| p.aumid.as_deref() == Some(key.as_str())) {
            continue;
        }
        let mut pids: Vec<u32> = tasks.iter().map(|t| t.pid).collect();
        pids.sort_unstable();
        pids.dedup();
        let started: Vec<Vec<String>> = pids.into_iter().filter_map(&process_args).collect();
        for p in theirs {
            let Some(args) = pin_args(&p.launch) else { continue };
            if started.iter().any(|s| started_by(&args, s)) {
                found.push((args.len(), &p.launch, key));
            }
        }
    }
    // the pin that says most about how it starts goes first; the sort keeps the pins' own order among equals
    found.sort_by_key(|(n, ..)| std::cmp::Reverse(*n));
    let mut out = Claims::new();
    for (_, launch, key) in found {
        if !out.iter().any(|(l, k)| l == launch || k == key) {
            out.push((launch.clone(), key.to_string()));
        }
    }
    let mut n = 0;
    while n < groups.len() {
        let theirs: Vec<&PinnedApp> = sharing.iter().copied().filter(|p| p.exe.as_deref() == Some(groups[n].0.as_str()) && !out.iter().any(|(l, _)| *l == p.launch)).collect();
        if !theirs.is_empty() && !pins.iter().any(|p| p.aumid.as_deref() == Some(groups[n].0.as_str())) {
            let group = std::mem::take(&mut groups[n]);
            let parts = split_by_pin(&theirs, group, &pin_args, &process_args, &mut out);
            let count = parts.len();
            groups.splice(n..=n, parts);
            n += count;
        } else {
            n += 1;
        }
    }
    out
}

/// A group named after the program that the pins `theirs` share, split into the windows each of them started; `out` gets what is
/// surely a pin's. AutoCAD and Advance Steel give their processes no id on some PCs, so both are the group `acad.exe`, and AutoCAD
/// alone went to the first of the two pins (issue 7732). Windows no pin started stay under the program's own name while a pin is left
/// for them, else with the first pin's, so they never become an icon of their own. Pure.
fn split_by_pin(
    theirs: &[&PinnedApp],
    (key, tasks): (String, Vec<Task>),
    pin_args: impl Fn(&Launch) -> Option<Vec<String>>,
    process_args: impl Fn(u32) -> Option<Vec<String>>,
    out: &mut Claims,
) -> Vec<(String, Vec<Task>)> {
    let args: Vec<Option<Vec<String>>> = theirs.iter().map(|p| pin_args(&p.launch)).collect();
    let mut owners: HashMap<u32, Option<usize>> = HashMap::new();
    for t in &tasks {
        owners.entry(t.pid).or_insert_with(|| {
            let started = process_args(t.pid)?;
            // the pin that says most about how it starts; the first one among equals
            let fits = args.iter().enumerate().filter_map(|(i, a)| a.as_ref().filter(|a| started_by(a, &started)).map(|a| (i, a.len())));
            fits.max_by_key(|&(i, len)| (len, std::cmp::Reverse(i))).map(|(i, _)| i)
        });
    }
    let owner = |t: &Task| owners.get(&t.pid).copied().flatten();
    let claimed: Vec<usize> = (0..theirs.len()).filter(|i| owners.values().any(|o| *o == Some(*i))).collect();
    let Some(&first) = claimed.first() else { return vec![(key, tasks)] };
    // (the part that keeps the program's name: the windows no pin started, or the first pin's)
    let rest_alone = claimed.len() < theirs.len() && tasks.iter().any(|t| owner(t).is_none());
    let mut parts: Vec<(String, Vec<Task>)> = Vec::new();
    for t in tasks {
        let o = owner(&t).or((!rest_alone).then_some(first));
        let name = match o {
            // (still a path to whoever looks at it, and it still ends in the program's file name)
            Some(i) if rest_alone || i != first => format!("{i}>{key}"),
            _ => key.clone(),
        };
        if let Some(i) = o
            && !out.iter().any(|(l, _)| *l == theirs[i].launch)
        {
            out.push((theirs[i].launch.clone(), name.clone()));
        }
        match parts.iter_mut().find(|(k, _)| *k == name) {
            Some((_, windows)) => windows.push(t),
            None => parts.push((name, vec![t])),
        }
    }
    parts
}

/// Whether a process with the arguments `process` was started by a pin with the arguments `pin`: the same ones, or those and more (a
/// file dropped on the pin comes after its own). A pin without arguments only started a process without any.
fn started_by(pin: &[String], process: &[String]) -> bool {
    if pin.is_empty() { process.is_empty() } else { process.starts_with(pin) }
}

/// The arguments a pin starts its program with. A shortcut is read once, and again when its file has changed.
fn pin_args(launch: &Launch) -> Option<Vec<String>> {
    type Read = (Option<SystemTime>, Option<Vec<String>>);
    static LINKS: Mutex<Option<HashMap<PathBuf, Read>>> = Mutex::new(None);
    let changed = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    match launch {
        Launch::Exe { args, .. } => Some(super::launch::split(args)),
        Launch::Packaged(_) => None,
        Launch::Link(path) => {
            let now = changed(path);
            let known = LINKS.lock().ok()?.as_ref().and_then(|m| m.get(path)).filter(|(at, _)| *at == now).map(|(_, args)| args.clone());
            if let Some(args) = known {
                return args;
            }
            // (read outside the lock: a shortcut can lie on a slow disk)
            let args = super::pins::read_link(path).map(|f| super::launch::split(&f.args));
            LINKS.lock().ok()?.get_or_insert_with(HashMap::new).insert(path.clone(), (now, args.clone()));
            args
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::model::{DockItem, IconSource, merge};
    use super::*;

    const ACAD: &str = r"c:\autocad\acad.exe";
    const ACAD_ID: &str = "autodesk.autocad.acad.26.0";
    const STEEL_ID: &str = "autodesk.autocad.advs.26.0";

    fn words(args: &str) -> Vec<String> {
        args.split_whitespace().map(str::to_string).collect()
    }

    fn pin(name: &str, args: &str) -> PinnedApp {
        PinnedApp { name: name.into(), aumid: None, exe: Some(ACAD.into()), launch: Launch::Exe { path: ACAD.into(), args: args.into() }, icon: IconSource::File(ACAD.into()) }
    }

    fn group(id: &str, pid: u32) -> (String, Vec<Task>) {
        let app_id = (id != ACAD).then(|| id.to_string());
        (id.into(), vec![Task { hwnd: pid as isize, title: String::new(), pid, exe: Some(ACAD.into()), app_id, minimized: false, relaunch: None }])
    }

    /// The claims when each process was started with these arguments.
    fn claimed(pins: &[PinnedApp], groups: &mut Vec<(String, Vec<Task>)>, started: &[(u32, &str)]) -> Claims {
        let pin_args = |l: &Launch| if let Launch::Exe { args, .. } = l { Some(words(args)) } else { None };
        claims_with(pins, groups, pin_args, |pid| started.iter().find(|(p, _)| *p == pid).map(|(_, args)| words(args)))
    }

    /// The windows each pin shows, by the pin's name.
    fn shown(pins: &[PinnedApp], groups: Vec<(String, Vec<Task>)>, claims: &Claims) -> Vec<(String, Vec<isize>)> {
        let items = merge(&with_ids(pins.into(), claims), groups, 0);
        items.into_iter().filter_map(|i| if let DockItem::App(a) = i { a.pinned.then_some((a.name, a.windows)) } else { None }).collect()
    }

    fn products() -> Vec<PinnedApp> {
        vec![pin("AutoCAD", "/product ACAD /language en-US"), pin("Advance Steel", "/language en-US /product ADVS /p <<ADVS>>")]
    }

    #[test]
    fn pins_of_one_program_get_the_windows_they_started() {
        let pins = products();
        let steel = (2, "/language en-US /product ADVS /p <<ADVS>>");
        // only the second product runs: the first pin stays idle
        let mut groups = vec![group(STEEL_ID, 2)];
        let claims = claimed(&pins, &mut groups, &[steel]);
        assert_eq!(shown(&pins, groups, &claims), vec![("AutoCAD".to_string(), vec![]), ("Advance Steel".to_string(), vec![2])]);
        // both run, the second one listed first
        let mut groups = vec![group(STEEL_ID, 2), group(ACAD_ID, 1)];
        let claims = claimed(&pins, &mut groups, &[steel, (1, "/product ACAD /language en-US")]);
        assert_eq!(shown(&pins, groups, &claims), vec![("AutoCAD".to_string(), vec![1]), ("Advance Steel".to_string(), vec![2])]);
    }

    #[test]
    fn a_window_no_pin_started_goes_to_the_pin_that_is_left() {
        // AutoCAD was opened with a drawing, so its arguments are no pin's
        let pins = products();
        let mut groups = vec![group(STEEL_ID, 2), group(ACAD_ID, 1)];
        let claims = claimed(&pins, &mut groups, &[(2, "/language en-US /product ADVS /p <<ADVS>>"), (1, r"C:\plans\house.dwg")]);
        assert_eq!(claims.len(), 1);
        assert_eq!(shown(&pins, groups, &claims), vec![("AutoCAD".to_string(), vec![1]), ("Advance Steel".to_string(), vec![2])]);
    }

    #[test]
    fn a_process_that_does_not_tell_its_arguments_is_matched_by_its_program() {
        let pins = products();
        let mut groups = vec![group(STEEL_ID, 2)];
        let claims = claimed(&pins, &mut groups, &[]);
        assert!(claims.is_empty());
        assert_eq!(shown(&pins, groups, &claims)[0], ("AutoCAD".to_string(), vec![2]), "As before: the first pin of the program");
    }

    #[test]
    fn nothing_is_asked_when_no_two_pins_share_a_program() {
        let asked = |_: u32| -> Option<Vec<String>> { panic!("A process was asked for its arguments") };
        let mut groups = vec![group(STEEL_ID, 2), group(ACAD, 1)];
        assert!(claims_with(&products()[..1], &mut groups, |_| Some(Vec::new()), asked).is_empty());
    }

    /// Advance Steel's pin stands first, as in the report: AutoCAD alone went to it.
    #[test]
    fn windows_without_an_id_go_to_the_pin_that_started_them() {
        let mut pins = products();
        pins.reverse();
        let (acad, steel) = ("/product ACAD /language en-US", "/language en-US /product ADVS /p <<ADVS>>");
        let both = |a: &[isize], s: &[isize]| vec![("Advance Steel".to_string(), s.to_vec()), ("AutoCAD".to_string(), a.to_vec())];
        let one = |started: &[(u32, &str)]| {
            let tasks = started.iter().flat_map(|(pid, _)| group(ACAD, *pid).1).collect();
            let mut groups = vec![(ACAD.to_string(), tasks)];
            let claims = claimed(&pins, &mut groups, started);
            shown(&pins, groups, &claims)
        };
        assert_eq!(one(&[(1, acad)]), both(&[1], &[]), "AutoCAD alone");
        assert_eq!(one(&[(2, steel)]), both(&[], &[2]), "Advance Steel alone");
        assert_eq!(one(&[(1, acad), (2, steel)]), both(&[1], &[2]));
        assert_eq!(one(&[(2, steel), (1, acad)]), both(&[1], &[2]));
        // a drawing opened with a double click: the pin that is left, or the first one when both run
        let drawing = (3, r"C:\plans\house.dwg");
        assert_eq!(one(&[drawing, (2, steel)]), both(&[3], &[2]));
        assert_eq!(one(&[(1, acad), drawing, (2, steel)]), both(&[1], &[3, 2]));
        assert_eq!(one(&[drawing]), both(&[], &[3]), "As before: the first pin of the program");
    }

    #[test]
    fn a_split_group_leaves_no_window_without_a_pin() {
        let pins = products();
        let tasks = (1..=3).flat_map(|pid| group(ACAD, pid).1).collect();
        let mut groups = vec![(ACAD.to_string(), tasks)];
        let claims = claimed(&pins, &mut groups, &[(1, "/product ACAD /language en-US"), (2, "/language en-US /product ADVS /p <<ADVS>>")]);
        assert_eq!(groups.iter().map(|(_, t)| t.len()).sum::<usize>(), 3);
        let items = merge(&with_ids((&pins[..]).into(), &claims), groups, 0);
        assert!(items.iter().all(|i| !matches!(i, DockItem::App(a) if !a.pinned)), "No icon beside the two pins");
    }

    #[test]
    fn the_pin_with_more_matching_arguments_wins() {
        let pins = [pin("Plain", ""), pin("Work", "--profile work"), pin("Work, safe", "--profile work --safe")];
        let mut groups = vec![group("app.work", 1), group("app.plain", 2)];
        let started = [(1, r"--profile work --safe C:\a.txt"), (2, "")];
        let claims = claimed(&pins, &mut groups, &started);
        assert_eq!(claims, vec![(pins[2].launch.clone(), "app.work".to_string()), (pins[0].launch.clone(), "app.plain".to_string())]);
    }

    #[test]
    fn this_process_tells_the_arguments_it_was_started_with() {
        let line = super::super::identity::command_line_of(std::process::id()).expect("Windows gives a program its own command line");
        let args: Vec<String> = super::super::launch::split(&line).into_iter().skip(1).collect();
        assert_eq!(args, std::env::args().skip(1).collect::<Vec<_>>());
    }
}
