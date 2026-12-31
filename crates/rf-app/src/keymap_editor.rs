//! Shortcut editor (Settings → Keyboard shortcuts): click a command, press the new keys.
//!
//! Capturing uses a keystroke interceptor, so the pressed keys never reach their current action
//! (pressing Ctrl+N while recording does not open a window). Escape cancels. The new binding is
//! stored in `settings.toml` → `[keybindings]`, and every shortcut is bound anew at once (`actions::rebind`): the new keys
//! replace the command's built-in ones, and after a reset the built-in ones are back and the custom ones gone, with no restart.

use gpui::*;

/// The command (short action name, e.g. "NewFolder") waiting for keys and when recording started (a forgotten capture expires).
#[derive(Default)]
pub struct KeyCapture(pub Option<(String, std::time::Instant)>);
impl Global for KeyCapture {}

const MODIFIER_KEYS: [&str; 6] = ["control", "shift", "alt", "platform", "function", ""];

/// GPUI keystroke string (`ctrl-shift-k`) from a keystroke, or `None` for a modifier-only press.
pub(crate) fn keys_of(k: &Keystroke) -> Option<String> {
    if MODIFIER_KEYS.contains(&k.key.as_str()) {
        return None;
    }
    let m = &k.modifiers;
    let mut s = String::new();
    if m.control {
        s.push_str("ctrl-");
    }
    if m.alt {
        s.push_str("alt-");
    }
    if m.shift {
        s.push_str("shift-");
    }
    if m.platform {
        s.push_str("win-");
    }
    s.push_str(&k.key);
    Some(s)
}

/// "ctrl-shift-k" → "Ctrl+Shift+K" (as shown in the UI).
/// A command whose shortcut was taken away (Delete or Backspace while recording; issue 1300: "they cannot be cleared to a blank
/// hotkey"): an entry of its own in `[keybindings]` under this key. Any entry for a command drops its built-in keys
/// (`actions::bind_defaults`), and this one binds no key (`actions::bind_user` skips it); ↺ brings the built-in keys back.
const CLEARED: &str = "none:";

pub(crate) fn cleared_key(action: &str) -> String {
    format!("{CLEARED}{action}")
}

pub(crate) fn is_cleared(keys: &str) -> bool {
    keys.starts_with(CLEARED)
}

pub fn pretty(keys: &str) -> String {
    if is_cleared(keys) {
        return "—".into();
    }
    if keys == rf_win::hotkey::DOUBLE_CTRL {
        return "Ctrl, Ctrl".into();
    }
    // "ctrl--" means Ctrl + minus: keep the trailing '-' as the key
    if let Some(mods) = keys.strip_suffix("--") {
        let head = pretty(mods);
        return if head.is_empty() { "-".into() } else { format!("{head}+-") };
    }
    keys.split('-')
        .map(|p| match p {
            "ctrl" => "Ctrl".to_string(),
            "alt" => "Alt".to_string(),
            "shift" => "Shift".to_string(),
            "win" => "Win".to_string(),
            k if k.chars().count() == 1 => k.to_uppercase(),
            k => {
                let mut c = k.chars();
                c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
            }
        })
        .collect::<Vec<_>>()
        .join("+")
}

/// Installs the interceptor once at startup.
pub fn init(cx: &mut App) {
    cx.set_global(KeyCapture::default());
    // when Ctrl was last tapped while HyperSearch's shortcut is recorded
    let tapped = std::cell::Cell::new(None::<std::time::Instant>);
    cx.intercept_keystrokes(move |ev, window, cx| {
        let Some((action, started)) = cx.global::<KeyCapture>().0.clone() else { return };
        let quick_search = action == crate::quick_search::CAPTURE_ACTION;
        let usb_stop = action == crate::usb_hotkey::CAPTURE_ACTION;
        if started.elapsed() > std::time::Duration::from_secs(15) {
            // left Settings without pressing anything: give the keyboard back
            cancel(cx);
            return;
        }
        cx.stop_propagation();
        if ev.keystroke.key == "escape" && !ev.keystroke.modifiers.modified() {
            cancel(cx);
            window.refresh();
            return;
        }
        // Del gives a command its own Del back (issue 6080)
        let own = cx.global::<crate::settings::Settings>().keybindings.keys_of(&action).is_some();
        if ev.keystroke.key == "delete" && !ev.keystroke.modifiers.modified() && del_comes_back(&action, own) {
            cx.global_mut::<KeyCapture>().0 = None;
            reset(&action, cx);
            window.refresh();
            return;
        }
        if action == crate::quick_search::PREVIEW_CAPTURE {
            // the keys of the preview in HyperSearch: a setting, used in that window only; Delete or Backspace alone takes them away
            let clear = matches!(ev.keystroke.key.as_str(), "delete" | "backspace") && !ev.keystroke.modifiers.modified();
            let Some(keys) = (if clear { Some(String::new()) } else { keys_of(&ev.keystroke).filter(|k| crate::quick_search::preview_can_have(k)) }) else { return };
            cx.global_mut::<KeyCapture>().0 = None;
            crate::settings::update(cx, |s| s.quick_search_preview_keys = keys);
            window.refresh();
            return;
        }
        // Delete or Backspace alone: the command keeps no shortcut at all (not for a global hotkey's); one that has none gets the
        // key itself (issue 6080)
        let none = has_no_keys(&action, cx.global::<crate::settings::Settings>().keybindings.keys_of(&action));
        let clear = !quick_search && !usb_stop && !none && matches!(ev.keystroke.key.as_str(), "delete" | "backspace") && !ev.keystroke.modifiers.modified()
            && !(ev.keystroke.key == "delete" && del_alone(&action, own));
        // Ctrl twice is a shortcut for HyperSearch alone (Windows' hotkeys take no modifier by itself, and only its one is heard in
        // another way). More time than when it is used: the keys are being tried out here
        let taps = tapped.take().filter(|t| *t > started && t.elapsed() < std::time::Duration::from_millis(800));
        let ctrl = cfg!(windows) && quick_search && ev.keystroke.key == "control";
        let twice = ctrl && taps.is_some();
        if ctrl && !twice {
            tapped.set(Some(std::time::Instant::now()));
        }
        let recorded = if clear {
            Some(cleared_key(&action))
        } else if twice {
            Some(rf_win::hotkey::DOUBLE_CTRL.to_string())
        } else {
            keys_of(&ev.keystroke)
        };
        let Some(keys) = recorded else { return };
        cx.global_mut::<KeyCapture>().0 = None;
        if quick_search {
            // the quick search's global shortcut: a setting, not an action binding
            crate::settings::update(cx, |s| s.quick_search_keys = keys.clone());
            crate::quick_search::resync(cx);
            window.refresh();
            return;
        }
        if usb_stop {
            // the USB stop global shortcut: a setting too, like the quick search's
            crate::settings::update(cx, |s| s.usb_stop_hotkey_keys = keys.clone());
            crate::usb_hotkey::resync(cx);
            window.refresh();
            return;
        }
        crate::settings::update(cx, |s| {
            // one custom shortcut per command; keys another command has too are kept by both (issue 5006)
            s.keybindings.record(&keys, &action);
        });
        crate::actions::rebind(cx);
        window.refresh();
    })
    .detach();
}

/// Whether Delete, pressed while `action` is recorded, sets its built-in Del again instead of taking the shortcut away: only for a
/// command that has Del of its own (Move to Recycle Bin), and only once it was changed or cleared (`own`). On an unchanged one
/// Delete sets Del alone where second keys stand beside it (see `del_alone`) and clears otherwise.
fn del_comes_back(action: &str, own: bool) -> bool {
    own && crate::command_palette::shortcut_entries().iter().any(|(_, built_in, a)| a == action && *built_in == "Del")
}

/// Whether Delete pressed while an unchanged `action` is recorded sets Del alone instead of taking the shortcut away:
/// only for a command that has Del of its own and second keys besides (Move to Recycle Bin and its Ctrl+D in issue 8378).
/// Recording Del alone frees the second keys for another command. Backspace and the row button still take it away.
fn del_alone(action: &str, own: bool) -> bool {
    !own
        && crate::command_palette::shortcut_entries().iter().any(|(_, built_in, a)| a == action && *built_in == "Del")
        && SECOND_KEYS.iter().any(|(_, a)| *a == action)
}

/// Whether `action` has no shortcut now: `own`, the user's entry for it, is the cleared one, or there is neither one nor a built-in
/// shortcut.
pub(crate) fn has_no_keys(action: &str, own: Option<&str>) -> bool {
    match own {
        Some(keys) => is_cleared(keys),
        None => crate::command_palette::shortcut_entries().iter().any(|(_, built_in, a)| a == action && built_in.is_empty()),
    }
}

/// Takes the shortcut of `action` away: the row's own button, for the mouse (issue 6080).
pub fn clear(action: &str, cx: &mut App) {
    cancel(cx);
    let action = action.to_string();
    crate::settings::update(cx, |s| s.keybindings.record(&cleared_key(&action), &action));
    crate::actions::rebind(cx);
}

pub fn start(action: String, cx: &mut App) {
    let quick_search = action == crate::quick_search::CAPTURE_ACTION;
    let usb_stop = action == crate::usb_hotkey::CAPTURE_ACTION;
    // recording a global shortcut was given up for another command: it comes back
    if !quick_search && capturing(cx).as_deref() == Some(crate::quick_search::CAPTURE_ACTION) {
        crate::quick_search::resync(cx);
    }
    if !usb_stop && capturing(cx).as_deref() == Some(crate::usb_hotkey::CAPTURE_ACTION) {
        crate::usb_hotkey::resync(cx);
    }
    let started = std::time::Instant::now();
    if quick_search || usb_stop {
        // the current global shortcut would swallow the keys being recorded
        if quick_search {
            crate::quick_search::release_for_capture();
        } else {
            crate::usb_hotkey::release_for_capture();
        }
        // left without pressing anything (the window closed, another app came up): the
        // shortcut comes back by itself, it would otherwise stay off until a key reaches us
        let wanted = action.clone();
        cx.spawn(async move |cx| {
            cx.background_executor().timer(std::time::Duration::from_secs(16)).await;
            cx.update(|cx| {
                let still = cx.global::<KeyCapture>().0.as_ref().is_some_and(|(a, t)| *a == wanted && *t == started);
                if still {
                    cx.global_mut::<KeyCapture>().0 = None;
                    if quick_search {
                        crate::quick_search::resync(cx);
                    } else {
                        crate::usb_hotkey::resync(cx);
                    }
                    cx.refresh_windows();
                }
            });
        })
        .detach();
    }
    cx.global_mut::<KeyCapture>().0 = Some((action, started));
}

/// Ends a recording without a new shortcut. A global shortcut that was let go for it (`start`) comes back.
pub fn cancel(cx: &mut App) {
    let Some(action) = capturing(cx) else { return };
    cx.global_mut::<KeyCapture>().0 = None;
    if action == crate::quick_search::CAPTURE_ACTION {
        crate::quick_search::resync(cx);
    }
    if action == crate::usb_hotkey::CAPTURE_ACTION {
        crate::usb_hotkey::resync(cx);
    }
}

pub fn capturing(cx: &App) -> Option<String> {
    cx.try_global::<KeyCapture>().and_then(|c| c.0.as_ref().map(|(a, _)| a.clone()))
}

/// User override for a command, if any (keys in GPUI syntax).
pub fn custom_keys(action: &str, cx: &App) -> Option<String> {
    cx.global::<crate::settings::Settings>()
        .keybindings
        .keys_of(action)
        .map(str::to_string)
}

/// The commands menus list with their built-in keys written out: those keys, and the command's action name.
const MENU_KEYS: &[(&str, &str)] = &[
    ("Enter", "OpenSelected"),
    ("Ctrl+V", "PasteItems"),
    ("Ctrl+Shift+C", "CopyPath"),
    ("Ctrl+Alt+D", "DuplicateItems"),
    ("Shift+Del", "DeletePermanently"),
    ("Ctrl+Shift+S", "AddToShelf"),
    ("F2", "RenameItem"),
    ("Shift+F5", "CopyToOtherPane"),
    ("Ctrl+Shift+`", "OpenTerminal"),
    ("Alt+Enter", "Properties"),
    ("Shift+Enter", "OpenSelectedInNewTab"),
    ("Ctrl+R", "Refresh"),
    ("Ctrl+Z", "Undo"),
    ("Ctrl+Y", "Redo"),
    ("Ctrl+H", "ToggleHidden"),
    ("Ctrl+A", "SelectAll"),
    ("Ctrl+,", "GoSettings"),
    ("Ctrl+Shift+1", "ViewDetails"),
    ("Ctrl+Shift+2", "ViewGrid"),
    ("Ctrl+Shift+3", "ViewColumns"),
    ("Ctrl+Shift+4", "ViewCards"),
    ("Ctrl+Shift+5", "ViewList"),
    ("Ctrl+Shift+6", "ViewPhotos"),
];

/// The commands Settings' list does not have whose built-in keys (`actions::bind`) a custom shortcut takes over, as it is bound
/// everywhere (issue 5006): (name, keys as shown,
/// action name). Compared with the listed ones by [`conflicts`]; the page has no rows for them.
const UNLISTED_KEYS: &[(&str, &str, &str)] = &[
    ("Aç", "Enter", "OpenSelected"),
    ("Sonraki alana geç", "Tab", "FocusNextPane"),
    ("Önceki alana geç", "Shift+Tab", "FocusPrevPane"),
    ("Numaralı sekmeye geç", "Ctrl+1", "SelectTab1"),
    ("Numaralı sekmeye geç", "Ctrl+2", "SelectTab2"),
    ("Numaralı sekmeye geç", "Ctrl+3", "SelectTab3"),
    ("Numaralı sekmeye geç", "Ctrl+4", "SelectTab4"),
    ("Numaralı sekmeye geç", "Ctrl+5", "SelectTab5"),
    ("Numaralı sekmeye geç", "Ctrl+6", "SelectTab6"),
    ("Numaralı sekmeye geç", "Ctrl+7", "SelectTab7"),
    ("Numaralı sekmeye geç", "Ctrl+8", "SelectTab8"),
    ("Numaralı sekmeye geç", "Ctrl+9", "SelectTab9"),
    ("Listede gezinme", "↓", "SelectNext"),
    ("Listede gezinme", "↑", "SelectPrev"),
    ("Listede gezinme", "←", "SelectLeft"),
    ("Listede gezinme", "→", "SelectRight"),
    ("Listede gezinme", "Home", "SelectFirst"),
    ("Listede gezinme", "End", "SelectLast"),
    ("Listede gezinme", "PageUp", "PageUp"),
    ("Listede gezinme", "PageDown", "PageDown"),
    ("Seçimi genişletme", "Shift+↓", "ExtendNext"),
    ("Seçimi genişletme", "Shift+↑", "ExtendPrev"),
    ("Seçimi genişletme", "Shift+←", "ExtendLeft"),
    ("Seçimi genişletme", "Shift+→", "ExtendRight"),
    ("Seçimi genişletme", "Shift+Home", "ExtendFirst"),
    ("Seçimi genişletme", "Shift+End", "ExtendLast"),
    ("Seçimi genişletme", "Shift+PageUp", "ExtendPageUp"),
    ("Seçimi genişletme", "Shift+PageDown", "ExtendPageDown"),
];

/// The other built-in keys (`actions::bind`) of commands in Settings: (keys as shown, action name). A custom
/// shortcut on them takes them over like the shown ones (issue 6322: Ctrl+R recorded for Recycle Bin, and Refresh lost it without a word).
const SECOND_KEYS: &[(&str, &str)] = &[
    ("Ctrl+Shift+P", "ToggleCommandPalette"),
    ("Ctrl+R", "Refresh"),
    ("Ctrl+D", "DeleteItems"),
    ("Ctrl+Insert", "CopyItems"),
    ("Shift+Insert", "PasteItems"),
    ("Alt+D", "FocusAddress"),
    ("Ctrl+E", "FocusSearch"),
    ("Ctrl+PageDown", "NextTab"),
    ("Ctrl+PageUp", "PrevTab"),
    ("Menu", "ShowContextMenu"),
    ("Ctrl++", "ZoomIn"),
    ("Back", "GoBack"),
    ("Forward", "GoForward"),
];

/// A custom shortcut replaces both defaults, including in the Settings search index (issue 6322).
pub fn row_keys(action: &str, primary: &str, custom: Option<&str>) -> String {
    if let Some(keys) = custom {
        return pretty(keys);
    }
    match SECOND_KEYS.iter().find(|(_, a)| *a == action) {
        Some((other, _)) => format!("{primary} / {other}"),
        None => primary.to_string(),
    }
}

/// The command that Backspace alone runs in the file list, by its action name: Back, or Up to the parent folder with the switch "Go
/// to the parent folder with Backspace". `None` once the user gave Backspace to a command: it is that command's own shortcut then (issue 6080).
pub fn backspace_command(s: &crate::settings::Settings) -> Option<&'static str> {
    (!crate::actions::backspace_is_taken(s)).then_some(if s.backspace_to_parent { "GoUp" } else { "GoBack" })
}

/// The keys in a command's row in Settings: [`row_keys`], and Backspace for the command it runs (`backspace`, from
/// [`backspace_command`]). Also beside the user's own keys, as those do not replace it.
///
/// WHY (issue 6322): nothing on the page said that Backspace goes back, or that it stops once another command has it. From then on
/// only that command shows it, and no clash is marked: giving it away is meant (issue 6080), and only taking it back would clear the mark.
pub fn row_keys_with_backspace(action: &str, primary: &str, custom: Option<&str>, backspace: Option<&str>) -> String {
    let keys = row_keys(action, primary, custom);
    if backspace != Some(action) {
        keys
    } else if keys.is_empty() || custom.is_some_and(is_cleared) {
        pretty("backspace")
    } else {
        format!("{keys} / {}", pretty("backspace"))
    }
}

/// The keys a menu shows beside a command it lists with its built-in keys `built_in` ("Ctrl+Shift+C"): the user's own when Settings ›
/// Keyboard shortcuts gave the command some (they replace the built-in ones, `actions::bind_defaults`), else `built_in`.
pub fn menu_keys(built_in: &'static str, cx: &App) -> SharedString {
    MENU_KEYS
        .iter()
        .find(|(k, _)| *k == built_in)
        .and_then(|(_, action)| custom_keys(action, cx))
        .map(|keys| pretty(&keys).into())
        .unwrap_or_else(|| built_in.into())
}

/// A menu row's keys for a command that has none of its own: the ones the user gave it, else nothing.
pub fn given_keys(action: &str, cx: &App) -> SharedString {
    custom_keys(action, cx).filter(|keys| !is_cleared(keys)).map(|keys| pretty(&keys)).unwrap_or_default().into()
}

/// A button's tooltip with the keys its command has now (issue 6326: a changed shortcut went on showing the built-in one): "Yenile  (F5)"
/// says the user's own keys, and only "Yenile" once the shortcut was taken away. `built_in` are the built-in keys as the command's
/// row in Settings has them; they are not read from `tip`, because some languages translate them ("Strg+T").
pub fn current_tip(tip: &str, built_in: &str, cx: &App) -> String {
    tip_with_keys(tip, built_in, &|action| custom_keys(action, cx))
}

fn tip_with_keys(tip: &str, built_in: &str, custom: &dyn Fn(&str) -> Option<String>) -> String {
    let keys = command_of(built_in).and_then(|action| custom(&action));
    let (Some(keys), Some((words, rest))) = (keys, tip.split_once("  (")) else { return tip.to_string() };
    // (what follows the keys stays: "Yeni sekme  (Ctrl+T) · sağ tık: tüm sekmeler")
    let after = rest.split_once(')').map_or("", |(_, after)| after);
    if is_cleared(&keys) { format!("{words}{after}") } else { format!("{words}  ({}){after}", pretty(&keys)) }
}

/// The action name of the command with these built-in keys: its keys in Settings, or its second ones (the palette's Ctrl+Shift+P).
fn command_of(built_in: &str) -> Option<String> {
    if built_in.is_empty() {
        return None;
    }
    crate::command_palette::shortcut_entries()
        .into_iter()
        .find(|(_, keys, _)| *keys == built_in)
        .map(|(_, _, action)| action)
        .or_else(|| SECOND_KEYS.iter().find(|(keys, _)| *keys == built_in).map(|(_, action)| action.to_string()))
}

/// A shortcut as compared between commands: "Ctrl+Shift+K" and "ctrl-shift-k" are the same,
/// as are the arrows and Del of the built-in list and the names GPUI gives those keys.
pub fn canon(shown: &str) -> String {
    shown
        .to_lowercase()
        .split('+')
        .map(|k| match k.trim() {
            "←" => "left",
            "→" => "right",
            "↑" => "up",
            "↓" => "down",
            "del" => "delete",
            k => k,
        })
        .collect::<Vec<_>>()
        .join("+")
}

/// Commands whose keys another command has too: action name → the other command's label. The other one may be off the list
/// ([`UNLISTED_KEYS`]), and the keys may be ones the list does not show ([`SECOND_KEYS`]).
/// `entries` is (label, built-in keys as shown, action name); a custom shortcut replaces the
/// built-in one in the comparison.
pub fn conflicts(entries: &[(&'static str, &'static str, String)], custom: &dyn Fn(&str) -> Option<String>) -> std::collections::HashMap<String, &'static str> {
    let mut all = entries.to_vec();
    // (one moved in settings.toml by hand has freed its built-in keys, as `custom` says; one cleared there has no keys at all)
    let unlisted = UNLISTED_KEYS.iter().filter(|(_, _, a)| !custom(a).is_some_and(|k| is_cleared(&k)));
    all.extend(unlisted.map(|&(label, keys, action)| (crate::i18n::t(label), keys, action.to_string())));
    // (a command with keys of its own has none of its built-in ones)
    let second = SECOND_KEYS.iter().filter(|(_, a)| custom(a).is_none());
    all.extend(second.filter_map(|&(keys, action)| entries.iter().find(|(_, _, a)| a == action).map(|(label, _, a)| (*label, keys, a.clone()))));
    conflicts_on(&all, custom, &|digit| rf_win::keys::shifted_char(0x30 + digit as u16))
}

/// A shortcut with Shift and a digit, in the form the keyboard gives it: "ctrl+shift+2" is "ctrl+@" on a US layout (GPUI reports
/// Shift+digit as the character the layout makes of it, without Shift), and that is how a recorded shortcut is written. So the
/// built-in "Ctrl+Shift+2" and a custom "ctrl-@" are the same keys there. `shifted` gives the layout's character for a digit; the
/// forms `actions::bind_layout_shifted` does not bind (a letter or digit, or a sign of the zoom keys) are left as they are.
fn typed_form(canon: &str, shifted: &dyn Fn(u8) -> Option<String>) -> String {
    let parts: Vec<&str> = canon.split('+').collect();
    let (Some(last), true) = (parts.last(), parts.contains(&"shift")) else { return canon.to_string() };
    let Some(digit) = (last.len() == 1).then(|| last.as_bytes()[0]).filter(u8::is_ascii_digit) else { return canon.to_string() };
    match shifted(digit - b'0') {
        Some(ch) if !ch.chars().any(|c| c.is_alphanumeric()) && !matches!(ch.as_str(), "+" | "-" | "=") => {
            let mods: Vec<&str> = parts[..parts.len() - 1].iter().copied().filter(|p| *p != "shift").collect();
            if mods.is_empty() { ch } else { format!("{}+{ch}", mods.join("+")) }
        }
        _ => canon.to_string(),
    }
}

/// The keys of a command as people may type them to find it, beside the way the list shows them: [`canon`], and for a recorded
/// "Ctrl+@" the "ctrl+shift+2" that was pressed (see [`typed_form`]).
pub fn typed_names(shown: &str) -> String {
    typed_names_on(shown, &|digit| rf_win::keys::shifted_char(0x30 + digit as u16))
}

fn typed_names_on(shown: &str, shifted: &dyn Fn(u8) -> Option<String>) -> String {
    let keys = canon(shown);
    let (mods, last) = keys.rsplit_once('+').map_or(("", keys.as_str()), |(mods, last)| (mods, last));
    // (only a sign can come from a digit; the layout is not asked about the other keys)
    if last.chars().count() != 1 || last.chars().any(char::is_alphanumeric) {
        return keys;
    }
    let mods = if mods.is_empty() { String::new() } else { format!("{mods}+") };
    match (0..=9).map(|d| format!("{mods}shift+{d}")).find(|pressed| typed_form(pressed, shifted) == keys) {
        Some(pressed) => format!("{keys} {pressed}"),
        None => keys,
    }
}

fn conflicts_on(entries: &[(&'static str, &'static str, String)], custom: &dyn Fn(&str) -> Option<String>, shifted: &dyn Fn(u8) -> Option<String>) -> std::collections::HashMap<String, &'static str> {
    let keys: Vec<Option<String>> = entries
        .iter()
        .map(|(_, built_in, action)| match custom(action) {
            // no keys at all: two of these are not the same shortcut (issue 6080)
            Some(k) if is_cleared(&k) => None,
            Some(k) => Some(typed_form(&canon(&pretty(&k)), shifted)),
            None if built_in.is_empty() => None,
            None => Some(typed_form(&canon(built_in), shifted)),
        })
        .collect();
    let mut out = std::collections::HashMap::new();
    for (i, k) in keys.iter().enumerate() {
        let Some(k) = k else { continue };
        // only shortcuts the user set are reported: the built-in list may share a key between
        // commands that apply in different places
        if let Some(j) = (0..keys.len()).find(|&j| entries[j].2 != entries[i].2 && keys[j].as_ref() == Some(k) && (custom(&entries[i].2).is_some() || custom(&entries[j].2).is_some())) {
            out.insert(entries[i].2.clone(), entries[j].0);
        }
    }
    out
}

pub fn reset(action: &str, cx: &mut App) {
    let action = action.to_string();
    crate::settings::update(cx, |s| s.keybindings.remove(&action));
    crate::actions::rebind(cx);
}

#[cfg(test)]
mod tests {
    use super::pretty;

    /// Issue 1300: a command's shortcut can be taken away (Delete while recording): shown as a dash, and never bound to a key.
    #[test]
    fn a_cleared_shortcut_shows_as_a_dash_and_binds_nothing() {
        let keys = super::cleared_key("EditFiles");
        assert_eq!(pretty(&keys), "—");
        assert!(super::is_cleared(&keys));
        assert!(!super::is_cleared("f4"));
    }

    #[test]
    fn the_commands_whose_keys_menus_show_are_commands_settings_lists() {
        // Open keeps its keys outside Settings.
        let entries = crate::command_palette::shortcut_entries();
        for (_, action) in super::MENU_KEYS {
            assert!(entries.iter().any(|(_, _, a)| a == action) || *action == "OpenSelected", "{action}");
        }
    }

    /// Issue 6326: the toolbar's tooltips went on naming F5 after Refresh was given another key.
    #[test]
    fn a_tooltip_names_the_keys_the_command_has_now() {
        let tip = |tip: &str, built_in: &str, keys: Option<&str>| super::tip_with_keys(tip, built_in, &|_| keys.map(str::to_string));
        assert_eq!(tip("Refresh  (F5)", "F5", None), "Refresh  (F5)");
        assert_eq!(tip("Refresh  (F5)", "F5", Some("ctrl-f8")), "Refresh  (Ctrl+F8)");
        assert_eq!(tip("Refresh  (F5)", "F5", Some(&super::cleared_key("Refresh"))), "Refresh");
        // the words after the keys stay, and keys a language translates are replaced too
        assert_eq!(tip("Neuer Tab  (Strg+T) · Rechtsklick: alle Tabs", "Ctrl+T", Some("f8")), "Neuer Tab  (F8) · Rechtsklick: alle Tabs");
        assert_eq!(tip("New tab  (Ctrl+T) · right-click: all tabs", "Ctrl+T", Some(&super::cleared_key("NewTab"))), "New tab · right-click: all tabs");
        // a button without keys
        assert_eq!(tip("Shelf", "", Some("f8")), "Shelf");
    }

    #[test]
    fn the_keys_in_the_toolbars_tooltips_belong_to_their_commands() {
        for (keys, action) in [
            ("Alt+←", "GoBack"), ("Alt+→", "GoForward"), ("Alt+↑", "GoUp"), ("F5", "Refresh"), ("Ctrl+F", "FocusSearch"),
            ("Ctrl+Shift+P", "ToggleCommandPalette"), ("Ctrl+T", "NewTab"), ("Ctrl+Shift+N", "NewFolder"), ("Ctrl+X", "CutItems"),
            ("Ctrl+C", "CopyItems"), ("Ctrl+V", "PasteItems"), ("F2", "RenameItem"), ("Del", "DeleteItems"), ("Alt+Enter", "Properties"),
            ("F4", "EditFiles"), ("Ctrl+Shift+`", "OpenTerminal"), ("Ctrl+H", "ToggleHidden"), ("Ctrl+Shift+D", "ToggleDualPane"),
            ("Ctrl+Z", "Undo"), ("Ctrl+Y", "Redo"), ("Ctrl+Shift+G", "ToggleAllGroups"), ("Alt+P", "TogglePreview"),
        ] {
            assert_eq!(super::command_of(keys).as_deref(), Some(action), "{keys}");
        }
    }

    #[test]
    fn a_custom_shortcut_on_another_commands_keys_is_reported() {
        let entries = [("Yeni sekme", "Ctrl+T", "NewTab".to_string()), ("Geri", "Alt+←", "GoBack".to_string()), ("Rafı göster/gizle", "", "ToggleShelf".to_string())];
        let none = |_: &str| None;
        assert!(super::conflicts(&entries, &none).is_empty());
        // the shelf gets Ctrl+T: both commands are marked, each naming the other
        let shelf = |a: &str| (a == "ToggleShelf").then(|| "ctrl-t".to_string());
        let c = super::conflicts(&entries, &shelf);
        assert_eq!(c.get("ToggleShelf"), Some(&"Yeni sekme"));
        assert_eq!(c.get("NewTab"), Some(&"Rafı göster/gizle"));
        assert_eq!(c.len(), 2);
        // an arrow key, written the way GPUI names it
        let back = |a: &str| (a == "ToggleShelf").then(|| "alt-left".to_string());
        assert_eq!(super::conflicts(&entries, &back).get("GoBack"), Some(&"Rafı göster/gizle"));
        // moving a command away from its built-in keys frees them
        let moved = |a: &str| match a {
            "NewTab" => Some("ctrl-alt-n".to_string()),
            "ToggleShelf" => Some("ctrl-t".to_string()),
            _ => None,
        };
        assert!(super::conflicts(&entries, &moved).is_empty());
    }

    /// Issue 6080: New tab and New window, both without a shortcut, were marked as having the same one.
    #[test]
    fn commands_without_a_shortcut_do_not_clash() {
        let entries = [("Yeni sekme", "Ctrl+T", "NewTab".to_string()), ("Yeni pencere", "Ctrl+N", "NewWindow".to_string())];
        let cleared = |a: &str| Some(super::cleared_key(a));
        assert!(super::conflicts(&entries, &cleared).is_empty());
    }

    /// Issue 6080: once taken away, Del could not be recorded for Move to Recycle Bin again.
    #[test]
    fn del_can_be_given_back_to_the_command_that_has_it() {
        assert!(super::del_comes_back("DeleteItems", true));
        assert!(!super::del_comes_back("DeleteItems", false), "unchanged: Delete takes it away");
        assert!(!super::del_comes_back("NewTab", true));
    }

    /// Issue 8378: Ctrl+D could not be given to Duplicate because Delete could not be set to Del alone.
    #[test]
    fn del_alone_frees_the_second_keys_of_the_command_that_has_del() {
        assert!(super::del_alone("DeleteItems", false));
        assert!(!super::del_alone("DeleteItems", true), "changed or cleared: Delete gives the built in keys back");
        assert!(!super::del_alone("NewTab", false));
        assert!(!super::del_alone("Refresh", false), "second keys but no Del of its own");
        let entries = crate::command_palette::shortcut_entries();
        let custom = |a: &str| match a {
            "DeleteItems" => Some("delete".to_string()),
            "DuplicateItems" => Some("ctrl-d".to_string()),
            _ => None,
        };
        assert!(super::conflicts(&entries, &custom).is_empty());
    }

    /// Issue 6322: Backspace goes back, and the page did not say so. The command it runs shows it, whatever other keys that command has,
    /// until another command has Backspace.
    #[test]
    fn the_command_backspace_runs_shows_it_in_its_row() {
        let mut s = crate::settings::Settings::default();
        let row = |s: &crate::settings::Settings, action: &str, primary: &str| {
            super::row_keys_with_backspace(action, primary, s.keybindings.keys_of(action), super::backspace_command(s))
        };
        assert_eq!(row(&s, "GoBack", "Alt+←"), "Alt+← / Back / Backspace");
        assert_eq!(row(&s, "GoUp", "Alt+↑"), "Alt+↑");
        // the switch gives it to the parent folder
        s.backspace_to_parent = true;
        assert_eq!(row(&s, "GoBack", "Alt+←"), "Alt+← / Back");
        assert_eq!(row(&s, "GoUp", "Alt+↑"), "Alt+↑ / Backspace");
        s.backspace_to_parent = false;
        // it goes back also when Back has another shortcut, or none
        s.keybindings.record("f9", "GoBack");
        assert_eq!(row(&s, "GoBack", "Alt+←"), "F9 / Backspace");
        s.keybindings.record(&super::cleared_key("GoBack"), "GoBack");
        assert_eq!(row(&s, "GoBack", "Alt+←"), "Backspace");
        s.keybindings.remove("GoBack");
        // given to another command, it is only that one's, with the switch on or off
        s.keybindings.record("backspace", "NewTab");
        for parent in [false, true] {
            s.backspace_to_parent = parent;
            assert_eq!(row(&s, "GoBack", "Alt+←"), "Alt+← / Back");
            assert_eq!(row(&s, "GoUp", "Alt+↑"), "Alt+↑");
            assert_eq!(row(&s, "NewTab", "Ctrl+T"), "Backspace");
        }
    }

    /// Issue 6080: Delete and Backspace take a shortcut away, so they can be recorded only for a command that has none.
    #[test]
    fn a_command_has_no_keys_when_cleared_or_without_a_built_in_shortcut() {
        assert!(super::has_no_keys("NewTab", Some(&super::cleared_key("NewTab"))));
        assert!(!super::has_no_keys("NewTab", None), "its built-in Ctrl+T");
        assert!(!super::has_no_keys("NewTab", Some("f9")));
        let bare = crate::command_palette::shortcut_entries().into_iter().find(|(_, built_in, _)| built_in.is_empty());
        if let Some((_, _, action)) = bare {
            assert!(super::has_no_keys(&action, None), "{action}");
        }
    }

    /// (a Discord report, 2026-12-04: Ctrl+Shift+2 recorded for another command was written "Ctrl+@" and nothing said that the
    /// cards layout already had those keys)
    #[test]
    fn a_recorded_shift_digit_is_the_same_keys_as_the_built_in_shortcut_written_with_shift() {
        let us = |d: u8| [")", "!", "@", "#", "$", "%", "^", "&", "*", "("].get(d as usize).map(|s| s.to_string());
        assert_eq!(super::typed_form("ctrl+shift+2", &us), "ctrl+@");
        assert_eq!(super::typed_form("ctrl+@", &us), "ctrl+@");
        assert_eq!(super::typed_form("ctrl+2", &us), "ctrl+2", "no Shift: the digit itself");
        assert_eq!(super::typed_form("ctrl+shift+k", &us), "ctrl+shift+k");
        // (Turkish Q: Shift+4 is "+", the zoom key: left as written, as it is left unbound)
        let tr = |d: u8| (d == 4).then(|| "+".to_string());
        assert_eq!(super::typed_form("ctrl+shift+4", &tr), "ctrl+shift+4");
        let entries = [("Kart görünümü", "Ctrl+Shift+2", "ViewGrid".to_string()), ("Oturumu kaydet", "", "SaveSession".to_string())];
        let recorded = |a: &str| (a == "SaveSession").then(|| "ctrl-@".to_string());
        let c = super::conflicts_on(&entries, &recorded, &us);
        assert_eq!(c.get("SaveSession"), Some(&"Kart görünümü"));
        assert_eq!(c.get("ViewGrid"), Some(&"Oturumu kaydet"));
    }

    /// Issue 5006: F8 recorded for a second command must leave both rows red, not take it from the first.
    #[test]
    fn two_commands_recorded_on_the_same_keys_are_both_reported() {
        let entries = crate::command_palette::shortcut_entries();
        let mut bindings = crate::settings::keybindings::Keybindings::default();
        bindings.record("f8", "CloseOtherTabs");
        bindings.record("f8", "CloseAllTabs");
        let custom = |a: &str| bindings.keys_of(a).map(str::to_string);
        let c = super::conflicts(&entries, &custom);
        assert!(c.contains_key("CloseOtherTabs") && c.contains_key("CloseAllTabs"), "{c:?}");
    }

    /// Issue 5004: the filter over the shortcut list finds a recorded Ctrl+Shift+2 by those keys too, not only by the "Ctrl+@" shown.
    #[test]
    fn a_recorded_shift_digit_is_found_by_the_keys_pressed() {
        let us = |d: u8| [")", "!", "@", "#", "$", "%", "^", "&", "*", "("].get(d as usize).map(|s| s.to_string());
        assert_eq!(super::typed_names_on("Ctrl+@", &us), "ctrl+@ ctrl+shift+2");
        assert_eq!(super::typed_names_on("Ctrl+Alt+@", &us), "ctrl+alt+@ ctrl+alt+shift+2");
        for keys in ["Ctrl+2", "Ctrl+Shift+K", "Ctrl+,", "Ctrl+-", "Alt+←", "—", ""] {
            assert_eq!(super::typed_names_on(keys, &us), super::canon(keys));
        }
    }

    #[test]
    fn settings_shows_both_defaults_until_the_command_is_changed() {
        assert_eq!(super::row_keys("Refresh", "F5", None), "F5 / Ctrl+R");
        assert_eq!(super::row_keys("Refresh", "F5", Some("f9")), "F9");
        assert_eq!(super::row_keys("Refresh", "F5", Some(&super::cleared_key("Refresh"))), "—");
    }

    /// Issue 5006: F1 recorded for New tab takes it from the command palette.
    #[test]
    fn a_custom_shortcut_on_the_command_palettes_keys_is_reported() {
        let entries = crate::command_palette::shortcut_entries();
        assert!(super::conflicts(&entries, &|_: &str| None).is_empty());
        let f1 = |a: &str| (a == "NewTab").then(|| "f1".to_string());
        let palette = crate::i18n::t("Komut paleti");
        assert_eq!(super::conflicts(&entries, &f1).get("NewTab"), Some(&palette));
        // the palette moved by hand in settings.toml: its built-in keys are free
        let moved = |a: &str| match a {
            "NewTab" => Some("f1".to_string()),
            "ToggleCommandPalette" => Some("ctrl-alt-k".to_string()),
            _ => None,
        };
        assert!(super::conflicts(&entries, &moved).is_empty());
        // and a shortcut taken away by hand frees them too
        let gone = |a: &str| match a {
            "NewTab" => Some("f1".to_string()),
            "ToggleCommandPalette" => Some(super::cleared_key(a)),
            _ => None,
        };
        assert!(super::conflicts(&entries, &gone).is_empty());
    }

    /// The table's keys are what `actions::bind` binds, and its commands are ones Settings' list does not have.
    #[test]
    fn the_unlisted_commands_have_those_built_in_keys_and_are_not_listed() {
        let actions = include_str!("actions.rs");
        let listed = crate::command_palette::shortcut_entries();
        for (_, keys, action) in super::UNLISTED_KEYS {
            let bound = format!("KeyBinding::new(\"{}\", {action},", super::canon(keys).replace('+', "-"));
            assert!(actions.contains(&bound), "{bound}");
            assert!(listed.iter().all(|(_, _, a)| a != action), "{action} is on Settings' list");
        }
    }

    /// Issue 6322: Ctrl+R recorded for another command takes it from Refresh, whose row shows F5.
    #[test]
    fn a_custom_shortcut_on_a_commands_second_keys_is_reported() {
        let entries = crate::command_palette::shortcut_entries();
        let label = |action: &str| entries.iter().find(|(_, _, a)| a == action).unwrap().0;
        for (keys, action) in super::SECOND_KEYS {
            let recorded = super::canon(keys).replace("ctrl++", "ctrl-+").replace("ctrl+", "ctrl-").replace("alt+", "alt-").replace("shift+", "shift-");
            let taken = |a: &str| (a == "NewTab").then(|| recorded.clone());
            let c = super::conflicts(&entries, &taken);
            assert_eq!(c.get("NewTab"), Some(&label(action)), "{keys}");
            assert_eq!(c.get(*action), Some(&label("NewTab")), "{keys}");
            // the other command moved to keys of its own, or left without any: these are free
            for own in ["ctrl-alt-f9".to_string(), super::cleared_key(action)] {
                let moved = |a: &str| if a == *action { Some(own.clone()) } else { taken(a) };
                assert!(super::conflicts(&entries, &moved).is_empty(), "{keys}");
            }
        }
    }

    /// A key bound in `actions::bind` and unknown here could be taken from its command without a word (issue 6322).
    #[test]
    fn every_built_in_key_is_known_to_the_clash_check() {
        // (Esc is not recorded; Backspace may be given away on purpose, issue 6080; the last three are the tree's and the dialogs' own Tab)
        const OTHERS: &[&str] = &["ClearSelection", "BackspaceBack", "LeaveTree", "DialogNext", "DialogPrev"];
        let entries = crate::command_palette::shortcut_entries();
        let mut known: std::collections::HashSet<(String, &str)> = entries.iter().map(|(_, k, a)| (super::canon(k), a.as_str())).collect();
        known.extend(super::UNLISTED_KEYS.iter().map(|(_, k, a)| (super::canon(k), *a)));
        known.extend(super::SECOND_KEYS.iter().map(|(k, a)| (super::canon(k), *a)));
        let source = include_str!("actions.rs").split("mod tests {").next().unwrap();
        let mut seen = 0;
        for rest in source.split("KeyBinding::new(\"").skip(1) {
            let (keys, rest) = rest.split_once("\", ").unwrap();
            let action = rest.split(',').next().unwrap();
            seen += 1;
            assert!(OTHERS.contains(&action) || known.contains(&(super::canon(&pretty(keys)), action)), "{keys} of {action}");
        }
        assert!(seen > 100, "{seen}");
    }

    #[test]
    fn pretty_keys() {
        assert_eq!(pretty("ctrl-shift-k"), "Ctrl+Shift+K");
        assert_eq!(pretty("alt-f4"), "Alt+F4");
        assert_eq!(pretty("ctrl-pageup"), "Ctrl+Pageup");
        assert_eq!(pretty("ctrl--"), "Ctrl+-");
        assert_eq!(pretty(rf_win::hotkey::DOUBLE_CTRL), "Ctrl, Ctrl");
    }
}
