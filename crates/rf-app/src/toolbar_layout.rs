//! The order of the command bar's buttons, the lines between them, and how each one is shown (issues 373, 374, 248, 258, 295).
//!
//! WHAT CAN BE ARRANGED: the buttons of the bar's left group (create, clipboard, item commands, "…", and in the Windows File Explorer
//! look Sort and View too), and lines ("sep") anywhere among them. The right group (filter, sort and view in the other look, the
//! preview pane) keeps its place, as Explorer's does. The user's own commands follow the left group.
//!
//! HOW IT IS KEPT (`Settings::toolbar_order`, `toolbar_look`): a list of names in order, with "sep" for a line; an empty list is the
//! default order. A name the list does not have stands in its default place at the end; a name the look does not use is skipped.
//! A button's look is "name=icon", "name=text" or "name=both"; a button not named there is drawn as it always was.
//!
//! Everything here is pure.

/// A line between two buttons, in the saved order.
pub const SEP: &str = "sep";

/// Where the bar's right side begins: the buttons after it in the order stand at the right, before the right group (issue 405, discussion
/// 676: "allow users to move items from the left side to the right side"). Every order has it once; by default at the end, with
/// nothing after it.
pub const GAP: &str = "gap";

/// The left group in the ordinary look, as it always stood.
/// (the three selection commands, issue 406, and the View menu's switches, issue 405, are off unless asked for, as Undo and Redo; so
/// is a button for each layout, issue 3562, and the folder organizer, issue 1887)
pub const DEFAULT: [&str; 37] = [
    "new", "newfolder", SEP, "cut", "copy", "paste", "rename", "share", "ferry", "rotateleft", "rotateright", "delete", "props", "edit", "terminal", "terminaladmin", "hidden", "extensions", "dual", "shelf", "refresh",
    "undo", "redo", "selectall", "selectnone", "invertsel", "selectsame", "compress", "extract", "organize",
    "viewdetails", "viewlist", "viewcards", "viewgrid", "viewphotos", "viewcolumns", "more",
];

/// The left group in the Windows File Explorer look (Sort and View stand in it there, Properties at its end).
pub const DEFAULT_EXPLORER: [&str; 40] = [
    "new", "newfolder", SEP, "cut", "copy", "paste", "rename", "share", "ferry", "rotateleft", "rotateright", "delete", "edit", "terminal", "terminaladmin", "hidden", "extensions", "dual", "shelf", "refresh", "undo",
    "redo", "selectall", "selectnone", "invertsel", "selectsame", "compress", "extract", "organize",
    "viewdetails", "viewlist", "viewcards", "viewgrid", "viewphotos", "viewcolumns", SEP, "sort", "view", "more", "props",
];

fn default_of(explorer: bool) -> &'static [&'static str] {
    if explorer { &DEFAULT_EXPLORER } else { &DEFAULT }
}

/// The left group's order for this look: the saved names that the look has (each button once, lines as saved), then the buttons the
/// saved list does not name, in their default order. An empty list is the default order with its lines.
pub fn order(saved: &[String], explorer: bool) -> Vec<String> {
    let default = default_of(explorer);
    if saved.is_empty() {
        return default.iter().map(|s| s.to_string()).chain(Some(GAP.to_string())).collect();
    }
    let mut out: Vec<String> = Vec::new();
    for name in saved {
        let known = name == SEP || name == GAP || default.contains(&name.as_str());
        if known && (name == SEP || !out.contains(name)) {
            out.push(name.clone());
        }
    }
    // (a button the saved list does not name goes to the left side, before the gap)
    let gap_at = out.iter().position(|o| o == GAP).unwrap_or(out.len());
    let missing: Vec<String> = default.iter().filter(|n| **n != SEP && !out.iter().any(|o| o == *n)).map(|n| n.to_string()).collect();
    out.splice(gap_at..gap_at, missing);
    if !out.iter().any(|o| o == GAP) {
        out.push(GAP.to_string());
    }
    out
}

/// The right group's buttons in the ordinary look and in the Windows File Explorer look (there Sort and View stand in the left group).
const RIGHT: [&str; 4] = ["filter", "sort", "view", "preview"];
const RIGHT_EXPLORER: [&str; 2] = ["filter", "preview"];

/// The right group's order (issue 405: "allow users to arrange the order of the items on the right side"): the saved names this look
/// has, each once, then the ones the saved list does not name in their default order.
pub fn right_order(saved: &[String], explorer: bool) -> Vec<String> {
    let all: &[&str] = if explorer { &RIGHT_EXPLORER } else { &RIGHT };
    let mut out: Vec<String> = saved.iter().filter(|n| all.contains(&n.as_str())).cloned().collect();
    out.dedup();
    for n in all {
        if !out.iter().any(|o| o == n) {
            out.push(n.to_string());
        }
    }
    out
}

/// The order after the entry at `ix` moved one place up (towards the start) or down. Out of range: unchanged.
pub fn moved(order: &[String], ix: usize, up: bool) -> Vec<String> {
    let mut v = order.to_vec();
    let other = if up { ix.checked_sub(1) } else { Some(ix + 1) };
    if let Some(j) = other.filter(|&j| j < v.len() && ix < v.len()) {
        v.swap(ix, j);
    }
    v
}

/// The order with a line added at the end (the user moves it where they want it).
pub fn with_line(order: &[String]) -> Vec<String> {
    let mut v = order.to_vec();
    v.push(SEP.to_string());
    v
}

/// The order without the entry at `ix` (a line the user takes away).
pub fn without(order: &[String], ix: usize) -> Vec<String> {
    let mut v = order.to_vec();
    if ix < v.len() {
        v.remove(ix);
    }
    v
}

/// What is drawn, in order, from what each entry gives (`None` for a line): no line at either end and never two together, so a
/// line next to a hidden button does not stand alone.
pub fn tidy<T>(items: Vec<Option<T>>) -> Vec<Option<T>> {
    let mut out: Vec<Option<T>> = Vec::with_capacity(items.len());
    for it in items {
        if it.is_none() && out.last().is_none_or(|l: &Option<T>| l.is_none()) {
            continue;
        }
        out.push(it);
    }
    while out.last().is_some_and(|l| l.is_none()) {
        out.pop();
    }
    out
}

/// One place of the bar's left group (or of the buttons moved to its right side), as wide as it was drawn, px.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    /// A line between two buttons.
    Line,
    /// A button with a menu of its own (New, Sort, "…"): it always stays.
    Menu(f32),
    /// A plain command: with no room for it, it is a row of the "…" menu.
    Command(f32),
}

/// How wide the places of one side are, with the gap after each, when the last commands (`left_out`) are not drawn; the lines are
/// tidied as on the bar.
pub fn places_width(places: &[Place], left_out: usize, line: f32, gap: f32) -> f32 {
    let commands = places.iter().filter(|p| matches!(p, Place::Command(_))).count();
    let mut keep = commands.saturating_sub(left_out);
    let mut shown = Vec::with_capacity(places.len());
    for p in places {
        match *p {
            Place::Line => shown.push(None),
            Place::Menu(w) => shown.push(Some(w)),
            Place::Command(w) if keep > 0 => {
                keep -= 1;
                shown.push(Some(w));
            }
            Place::Command(_) => {}
        }
    }
    tidy(shown).into_iter().map(|w| w.unwrap_or(line) + gap).sum()
}

/// How many commands, from the end of the order, the bar has no room for: they go into the "…" menu, as in Explorer. `left` and
/// `right` are the two sides of the gap, `room` the width there is for both, `now` how many are left out at present. A command comes
/// back only with a few pixels to spare: a width rounded differently must not take it in and out on every frame.
pub fn commands_left_out(left: &[Place], right: &[Place], room: f32, now: usize, line: f32, gap: f32) -> usize {
    let commands = |side: &[Place]| side.iter().filter(|p| matches!(p, Place::Command(_))).count();
    let (on_left, on_right) = (commands(left), commands(right));
    let least = |room: f32| {
        (0..on_left + on_right)
            .find(|&out| places_width(left, out.saturating_sub(on_right), line, gap) + places_width(right, out.min(on_right), line, gap) <= room)
            .unwrap_or(on_left + on_right)
    };
    let needed = least(room + 0.5);
    if needed >= now { needed } else { least(room - 4.).min(now) }
}

/// How many buttons of the right group a pane's own bar has room for (Settings → `dual_pane_own_toolbar`), `width` px wide: the last
/// ones are left out. WHY: they have no row in the "…" menu, and a pane can be dragged to a small part of the window, where the last
/// one stood cut in half at the edge. New and "…" always stay (in the Explorer look Sort and View too, they are in the left group).
pub fn right_buttons_that_fit(width: f32, explorer: bool) -> usize {
    // (as wide as they are drawn with their usual pictures, a few pixels to spare)
    let (always, each) = (if explorer { 250. } else { 150. }, 50.);
    ((width - always) / each).max(0.) as usize
}

/// Whether the View button menu leaves out the switch `key` because that item is already pinned as a button of the command bar
/// (discussion 2971): "hidden", "extensions", "dual" and "shelf" stand on the bar through `toolbar_extra`, and offering them in the
/// menu too shows the same option twice. With the bar hidden nothing is pinned on it, so the menu keeps every switch (as the More
/// menu does, issue 402).
pub fn view_item_pinned(show_toolbar: bool, toolbar_extra: &[String], key: &str) -> bool {
    show_toolbar && toolbar_extra.iter().any(|k| k == key)
}

/// How a button is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// As it always was (most are a picture; New and, in a wide window of the Explorer look, Sort and View have their word too).
    Auto,
    Icon,
    Text,
    Both,
}

impl Look {
    fn word(self) -> Option<&'static str> {
        match self {
            Look::Auto => None,
            Look::Icon => Some("icon"),
            Look::Text => Some("text"),
            Look::Both => Some("both"),
        }
    }

    /// Whether the picture is drawn, given what the button did before (`auto_icon`).
    pub fn icon(self) -> bool {
        self != Look::Text
    }

    /// Whether the word is drawn, given whether the button had it before (`auto_word`).
    pub fn word_shown(self, auto_word: bool) -> bool {
        match self {
            Look::Auto => auto_word,
            Look::Icon => false,
            Look::Text | Look::Both => true,
        }
    }
}

/// The look saved for button `name`.
pub fn look_of(saved: &[String], name: &str) -> Look {
    saved
        .iter()
        .filter_map(|e| e.split_once('='))
        .find(|(n, _)| *n == name)
        .map(|(_, l)| match l {
            "icon" => Look::Icon,
            "text" => Look::Text,
            "both" => Look::Both,
            _ => Look::Auto,
        })
        .unwrap_or(Look::Auto)
}

/// The saved looks with button `name` set to `look` (Auto takes it out).
pub fn with_look(saved: &[String], name: &str, look: Look) -> Vec<String> {
    let mut v: Vec<String> = saved.iter().filter(|e| e.split_once('=').is_none_or(|(n, _)| n != name)).cloned().collect();
    if let Some(w) = look.word() {
        v.push(format!("{name}={w}"));
    }
    v
}

/// The bar's pictures, px: small, medium (as they always were) and large.
pub fn icon_px(size: crate::settings::ToolbarIconSize) -> f32 {
    match size {
        crate::settings::ToolbarIconSize::Small => 14.0,
        crate::settings::ToolbarIconSize::Medium => 16.0,
        crate::settings::ToolbarIconSize::Large => 20.0,
    }
}

#[cfg(test)]
mod view_item_pinned_tests {
    use super::view_item_pinned;

    /// Discussion 2971: a View menu switch whose item is pinned to the toolbar is left out; unpinned, it is in the menu again.
    #[test]
    fn pinned_view_items_are_left_out_and_unpinned_ones_stay() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let all = ["hidden", "extensions", "dual", "shelf"];
        for key in all {
            assert!(!view_item_pinned(true, &s(&[]), key), "{key} unpinned: in the menu");
            assert!(view_item_pinned(true, &s(&[key]), key), "{key} pinned: left out of the menu");
        }
        let pinned = s(&["hidden", "extensions", "dual", "shelf"]);
        assert!(all.iter().all(|k| view_item_pinned(true, &pinned, k)), "all four pinned: all four left out");
        assert!(!view_item_pinned(true, &pinned, "preview"), "a key that is not one of the four is not affected");
        assert!(!view_item_pinned(false, &pinned, "hidden"), "the bar hidden: nothing is pinned on it, the menu keeps the switch");
    }
}

#[cfg(test)]
mod right_order_tests {
    use super::right_order;

    #[test]
    fn the_right_group_keeps_its_saved_order_and_gets_the_missing_buttons() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(right_order(&[], false), s(&["filter", "sort", "view", "preview"]));
        assert_eq!(right_order(&s(&["preview", "filter"]), false), s(&["preview", "filter", "sort", "view"]));
        // a name the look has not is left out (Sort stands in the left group of the Explorer look)
        assert_eq!(right_order(&s(&["sort", "preview"]), true), s(&["preview", "filter"]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn an_empty_list_is_the_default_order_and_a_saved_one_keeps_every_button_once() {
        let with_gap = |d: &[&str]| d.iter().chain(Some(&GAP)).map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(order(&[], false), with_gap(&DEFAULT));
        assert_eq!(order(&[], true), with_gap(&DEFAULT_EXPLORER));
        let o = order(&s(&["delete", "sep", "cut", "cut", "nonsense", "sort"]), false);
        assert_eq!(&o[..3], &s(&["delete", "sep", "cut"])[..], "the saved part, each button once, unknown names and Sort (not in this look) out");
        for name in DEFAULT.iter().filter(|n| **n != SEP) {
            assert_eq!(o.iter().filter(|x| x == name).count(), 1, "{name} once");
        }
        assert!(order(&s(&["sort"]), true).starts_with(&s(&["sort"])), "Sort is the Explorer look's");
    }

    /// Issue 405: buttons moved past the gap stand at the right; a button the saved list misses goes to the left side.
    #[test]
    fn the_gap_is_there_once_and_new_buttons_stay_left_of_it() {
        let o = order(&s(&["cut", "gap", "dual", "shelf", "gap"]), false);
        assert_eq!(o.iter().filter(|x| *x == GAP).count(), 1);
        let gap = o.iter().position(|x| x == GAP).unwrap();
        assert_eq!(&o[gap + 1..], &s(&["dual", "shelf"])[..], "what was after it stays after it");
        assert!(o[..gap].iter().any(|x| x == "copy"), "a button not named goes to the left");
    }

    /// Issue 1887: an order saved before the organizer's button was there stays as it was; the button joins it at the end of the left side.
    #[test]
    fn the_organize_button_does_not_move_a_saved_order() {
        for explorer in [false, true] {
            let saved: Vec<String> = order(&[], explorer).into_iter().filter(|n| n != "organize").rev().collect();
            let now = order(&saved, explorer);
            assert_eq!(now.iter().filter(|n| *n != "organize").cloned().collect::<Vec<_>>(), saved);
            let at = now.iter().position(|n| n == "organize").unwrap();
            assert_eq!(now[at + 1], GAP);
        }
    }

    #[test]
    fn entries_move_one_place_and_lines_come_and_go() {
        let o = s(&["a", "b", "c"]);
        assert_eq!(moved(&o, 1, true), s(&["b", "a", "c"]));
        assert_eq!(moved(&o, 1, false), s(&["a", "c", "b"]));
        assert_eq!(moved(&o, 0, true), o, "the first one cannot go up");
        assert_eq!(moved(&o, 2, false), o, "the last one cannot go down");
        assert_eq!(with_line(&o), s(&["a", "b", "c", "sep"]));
        assert_eq!(without(&s(&["a", "sep", "b"]), 1), s(&["a", "b"]));
    }

    #[test]
    fn lines_never_stand_at_the_ends_or_together() {
        let got = tidy(vec![None, Some(1), None, None, Some(2), None]);
        assert_eq!(got, vec![Some(1), None, Some(2)]);
        assert_eq!(tidy::<u8>(vec![None, None]), vec![]);
    }

    #[test]
    fn commands_with_no_room_leave_the_bar_from_the_end() {
        // New | Cut Copy Paste …, and on the right side one command: 50 + 9 + 3 * 36 + 40 + 36, a gap of 2 after each
        let left = [Place::Menu(50.), Place::Line, Place::Command(36.), Place::Command(36.), Place::Command(36.), Place::Menu(40.)];
        let right = [Place::Command(36.)];
        let out = |room: f32, now: usize| commands_left_out(&left, &right, room, now, 9., 2.);
        assert_eq!(places_width(&left, 0, 9., 2.) + places_width(&right, 0, 9., 2.), 257.);
        assert_eq!(out(257., 0), 0, "just enough: all stay");
        assert_eq!(out(256., 0), 1, "the last one of the order, the right side's, goes first");
        assert_eq!(out(218., 0), 2);
        assert_eq!(out(181., 0), 2);
        assert_eq!(out(180., 0), 3);
        assert_eq!(out(10., 0), 4, "the buttons with a menu stay whatever the width");
        // with no command left the line beside them goes too
        assert_eq!(places_width(&left, 3, 9., 2.), 50. + 9. + 40. + 6.);
        assert_eq!(places_width(&[Place::Command(36.), Place::Line, Place::Menu(40.)], 1, 9., 2.), 42.);
        assert_eq!(commands_left_out(&[], &[], 0., 0, 9., 2.), 0);
    }

    #[test]
    fn a_command_comes_back_only_with_room_to_spare() {
        let places = [Place::Command(36.), Place::Command(36.)];
        let out = |room: f32, now: usize| commands_left_out(&places, &[], room, now, 9., 2.);
        assert_eq!(out(76., 0), 0);
        assert_eq!(out(76., 1), 1, "it fits to the pixel, but it was out");
        assert_eq!(out(80., 1), 0);
        // the same width, whatever the count was before: it settles and stays
        for room in 0..90 {
            for now in 0..=2 {
                let settled = out(room as f32, now);
                assert_eq!(out(room as f32, settled), settled, "room {room}, now {now}");
            }
        }
    }

    #[test]
    fn a_narrow_panes_own_bar_leaves_out_its_last_right_hand_buttons() {
        let shown = |width: f32, explorer: bool| {
            let mut order = right_order(&[], explorer);
            order.truncate(right_buttons_that_fit(width, explorer));
            order
        };
        assert_eq!(shown(640., false), s(&RIGHT), "an ordinary pane has them all");
        assert_eq!(shown(322., false), s(&["filter", "sort", "view"]), "the preview's was cut in half here");
        assert_eq!(shown(322., true), s(&["filter"]));
        assert_eq!(shown(90., false), Vec::<String>::new());
        assert_eq!(shown(0., true), Vec::<String>::new());
    }

    #[test]
    fn a_buttons_look_is_saved_by_its_name() {
        let saved = with_look(&[], "cut", Look::Both);
        assert_eq!(look_of(&saved, "cut"), Look::Both);
        assert_eq!(look_of(&saved, "copy"), Look::Auto);
        let saved = with_look(&saved, "cut", Look::Text);
        assert_eq!(saved, s(&["cut=text"]), "one entry per button");
        assert_eq!(with_look(&saved, "cut", Look::Auto), Vec::<String>::new());
        assert!(!Look::Text.icon() && Look::Text.word_shown(false));
        assert!(Look::Auto.word_shown(true) && !Look::Icon.word_shown(true));
    }
}
