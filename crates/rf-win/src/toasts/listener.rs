//! The WinRT side of the notification list: a thread of its own (COM MTA, as the system sources of the control centre run; not the UI
//! thread, not the shell thread) that reads Windows' `UserNotificationListener`.
//!
//! [`watch`] is the open panel's: it reads the list at once and then waits on Windows' notification folder (falling back to
//! [`super::POLL_EVERY`] while waiting for access, confirming a removal, in made-up mode, or when the folder cannot be watched),
//! and tells its callback only when what it read differs from what it told last. It also does what the user asks of it: remove one
//! notification, clear the list. [`count_now`] is the closed bell's one-off read for the dot: it keeps nothing but a number.
//!
//! The access is read with `GetAccessStatus()` and the list is read only when that says `Allowed`. The call that shows a consent
//! prompt is never made (see the notes in `super`). Every property of every item is read with its own error check: a program whose
//! package cannot be described (a known failure of this API for programs without identity) still shows, under its AppUserModelID.

use std::collections::VecDeque;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use windows::UI::Notifications::Management::{UserNotificationListener, UserNotificationListenerAccessStatus};
use windows::UI::Notifications::{NotificationKinds, UserNotification};
use windows::core::HSTRING;

use super::hint::{db_stamp, log_notice, notifications_dir};
use super::{Access, Fake, HR_NOT_FOUND, HintTimer, PanelWait, REMOVE_ENV, RawAccess, RemoveWatch, Snapshot, Toast, access_of, batch_refused, fake_from_env, fake_toasts, now_unix, panel_wait, readable_count, removal_enabled, remove_burst_due, take_turn, unix_from_ticks};
use crate::sysstatus::{Subscription, init_mta};

enum Msg {
    /// Read again now (explicit refresh, or after a remove/clear).
    Read,
    /// The notification folder changed at this instant.
    Hint(Instant),
    Remove(u32),
    RemoveMany(Vec<u32>),
    Clear,
    Quit,
}

/// The open panel's reader. Dropping it ends the thread and the folder watch.
pub struct Watch {
    tx: Sender<Msg>,
    _end: Subscription,
}

impl Watch {
    /// The user clicked the small x of one notification.
    pub fn remove(&self, id: u32) {
        let _ = self.tx.send(Msg::Remove(id));
    }

    /// The user dismissed all notifications belonging to one app group.
    pub fn remove_many(&self, ids: Vec<u32>) {
        if !ids.is_empty() {
            let _ = self.tx.send(Msg::RemoveMany(ids));
        }
    }

    /// The user clicked "clear all".
    pub fn clear(&self) {
        let _ = self.tx.send(Msg::Clear);
    }

    /// Read now, without waiting for the next turn.
    pub fn refresh(&self) {
        let _ = self.tx.send(Msg::Read);
    }
}

/// Starts reading. `callback` runs on the reader's thread: with the first reading, then whenever a reading differs from the one
/// before. In the real mode, once access is granted the reader waits on Windows' notification folder (with self-echo suppression,
/// issue 824) instead of polling `GetNotificationsAsync` every `poll` seconds. The texts in it are the user's: the receiver keeps
/// them only while the panel is open.
pub fn watch(poll: Duration, callback: impl Fn(&Snapshot) + Send + 'static) -> Watch {
    let (tx, rx) = channel::<Msg>();
    let fake = fake_from_env();
    let dir = fake.is_none().then(|| notifications_dir().filter(|d| d.is_dir())).flatten();
    let hint_tx = tx.clone();
    let spawned = std::thread::Builder::new().name("rf-toasts".into()).spawn(move || {
        init_mta();
        // Start the folder watch on the reader thread so opening the panel never blocks the UI thread (issue 5190).
        let _dir_watch = dir.as_ref().and_then(|d| {
            crate::watch::watch_dir(d, Duration::from_millis(300), move || {
                let _ = hint_tx.send(Msg::Hint(Instant::now()));
            })
            .map_err(|e| log::debug!("notifications (panel): the folder cannot be watched ({e}); falling back to polling"))
            .ok()
        });
        let hinted = _dir_watch.is_some();
        // (in the made-up mode Windows is not asked at all, so there is no listener to remove anything from)
        let listener = if fake.is_some() { None } else { UserNotificationListener::Current().ok() };
        let mut fake_list = matches!(fake, Some(Fake::Many | Fake::Arriving)).then(|| fake_toasts(now_unix()));
        // (the made-up list that grows: it begins with its first notification, the others arrive one at each poll)
        let mut to_arrive: Vec<Toast> = match (&mut fake_list, fake) {
            (Some(list), Some(Fake::Arriving)) => list.split_off(1),
            _ => Vec::new(),
        };
        let mut refused = false;
        // (removing is off in the real mode unless asked for: nobody has seen Windows obey it for a program without identity)
        let removal_on = removal_enabled(fake, std::env::var(REMOVE_ENV).ok().as_deref());
        let mut removal = RemoveWatch::default();
        let mut last: Option<Snapshot> = None;
        let mut timer = HintTimer::default();
        let mut last_read: Option<Instant> = None;
        let mut need_read = true;
        // Pending non-remove messages pushed back while draining queued `Msg::Remove`s.
        let mut pending_msgs: VecDeque<Msg> = VecDeque::new();
        // Burst window for debouncing follow-up reads after rapid individual removals: (first, last).
        let mut remove_burst: Option<(Instant, Instant)> = None;
        loop {
            if need_read {
                need_read = false;
                remove_burst = None;
                let (reading, finished, wrote_self) = match fake {
                    Some(f) => (Some(fake_snapshot(f, fake_list.as_deref().unwrap_or_default())), Instant::now(), false),
                    None => {
                        let before = dir.as_deref().map(db_stamp);
                        let got = read(listener.as_ref());
                        let after = dir.as_deref().map(db_stamp);
                        let finished = Instant::now();
                        let may_read = got.as_ref().is_some_and(|s| s.access.may_read());
                        let wrote_self = may_read && matches!((before, after), (Some(a), Some(b)) if a != b);
                        (got, finished, wrote_self)
                    }
                };
                last_read = Some(finished);
                // (a reading that failed tells nobody and teaches nothing: see `take_turn`)
                let changed = if let Some(snap) = take_turn(reading, &mut removal, refused, removal_on, &mut last) {
                    callback(snap);
                    true
                } else {
                    false
                };
                if fake.is_none() {
                    log_notice("panel", timer.read_done(changed, finished, wrote_self));
                }
            }
            let remove_due = remove_burst_due(remove_burst);
            let deadline = if remove_due.is_some() {
                remove_due
            } else {
                match panel_wait(fake.is_some(), removal.pending(), last.as_ref().map(|s| s.access), hinted, timer.self_writes(), timer.due(last_read), poll) {
                    PanelWait::Poll(p) => Some(last_read.unwrap_or_else(Instant::now) + p),
                    PanelWait::Until(at) => at,
                }
            };
            let msg = if let Some(m) = pending_msgs.pop_front() {
                Some(m)
            } else {
                match deadline {
                    None => match rx.recv() {
                        Ok(m) => Some(m),
                        Err(_) => break,
                    },
                    Some(at) => match rx.recv_timeout(at.saturating_duration_since(Instant::now())) {
                        Ok(m) => Some(m),
                        Err(RecvTimeoutError::Timeout) => None,
                        Err(RecvTimeoutError::Disconnected) => break,
                    },
                }
            };
            match msg {
                Some(Msg::Quit) => break,
                Some(Msg::Read) => need_read = true,
                Some(Msg::Hint(at)) => timer.hint(at),
                None => {
                    if remove_burst.is_none()
                        && let Some(list) = fake_list.as_mut()
                        && !to_arrive.is_empty()
                    {
                        list.push(to_arrive.remove(0));
                    }
                    need_read = true;
                }
                Some(Msg::Remove(id)) if removal_on => {
                    // Drain queued individual removals so rapid clicks batch into one follow-up read (issue 5158).
                    let mut batch = vec![id];
                    while let Ok(next) = rx.try_recv() {
                        match next {
                            Msg::Remove(other) => {
                                if !batch.contains(&other) {
                                    batch.push(other);
                                }
                            }
                            other => pending_msgs.push_back(other),
                        }
                    }
                    removal.asked(batch.iter().copied());
                    if let Some(list) = fake_list.as_mut() {
                        list.retain(|t| !batch.contains(&t.id));
                    } else if let Some(l) = &listener {
                        // (a documented call; it is made only as the answer to the user's own click)
                        let mut succeeded = 0usize;
                        let mut non_not_found_failed = 0usize;
                        let mut first_error = None;
                        for &rid in &batch {
                            match l.RemoveNotification(rid) {
                                Ok(()) => succeeded += 1,
                                Err(e) => {
                                    let code = e.code().0;
                                    if code != HR_NOT_FOUND {
                                        non_not_found_failed += 1;
                                        first_error.get_or_insert(code);
                                    }
                                }
                            }
                        }
                        if non_not_found_failed > 0 {
                            log::warn!(
                                "notifications: RemoveNotification removed {} of {}; first error {:#010x}",
                                succeeded,
                                batch.len(),
                                first_error.unwrap_or(0)
                            );
                        }
                        if batch_refused(batch.len(), succeeded, non_not_found_failed) {
                            refused = true;
                        }
                    }
                    let now = Instant::now();
                    remove_burst = Some(match remove_burst {
                        Some((first, _)) => (first, now),
                        None => (now, now),
                    });
                }
                Some(Msg::Clear) if removal_on => {
                    let ids: Vec<u32> = last.iter().flat_map(|s| s.toasts.iter().map(|t| t.id)).collect();
                    removal.asked(ids.iter().copied());
                    if let Some(list) = fake_list.as_mut() {
                        list.clear();
                    } else if let Some(l) = &listener {
                        // One by one, the notifications that are listed. `ClearNotifications()` was tried first and FAILED on the
                        // user's machine (a program without package identity; seen in the log the first time "clear all" was
                        // pressed), and it would also clear what arrived after the list was read. Counts and the first error's
                        // number are logged, never a notification's text.
                        let mut first_error = None;
                        let failed = ids.iter().filter(|&&id| l.RemoveNotification(id).map_err(|e| first_error.get_or_insert(e.code().0)).is_err()).count();
                        if failed > 0 {
                            log::warn!("notifications: clear all removed {} of {}; first error {:#010x}", ids.len() - failed, ids.len(), first_error.unwrap_or(0));
                        } else {
                            log::info!("notifications: clear all removed {}", ids.len());
                        }
                        // (refused only when nothing at all could be removed: then the x and "clear all" are withdrawn)
                        refused = !ids.is_empty() && failed == ids.len();
                    }
                    need_read = true;
                }
                Some(Msg::RemoveMany(mut ids)) if removal_on => {
                    let mut seen = Vec::with_capacity(ids.len());
                    ids.retain(|id| {
                        if seen.contains(id) {
                            false
                        } else {
                            seen.push(*id);
                            true
                        }
                    });
                    if ids.is_empty() {
                        continue;
                    }
                    removal.asked(ids.iter().copied());
                    if let Some(list) = fake_list.as_mut() {
                        list.retain(|t| !ids.contains(&t.id));
                    } else if let Some(l) = &listener {
                        // One by one, matching `Msg::Clear` (`ClearNotifications()` fails for unpackaged apps).
                        // Counts and the first error's number are logged, never a notification's text.
                        let mut first_error = None;
                        let failed = ids.iter().filter(|&&id| l.RemoveNotification(id).map_err(|e| first_error.get_or_insert(e.code().0)).is_err()).count();
                        if failed > 0 {
                            log::warn!("notifications: group clear removed {} of {}; first error {:#010x}", ids.len() - failed, ids.len(), first_error.unwrap_or(0));
                        } else {
                            log::info!("notifications: group clear removed {}", ids.len());
                        }
                        refused = !ids.is_empty() && failed == ids.len();
                    }
                    need_read = true;
                }
                // (the panel does not offer them when removing is off; a stray message does nothing)
                Some(Msg::Remove(_) | Msg::RemoveMany(_) | Msg::Clear) => {}
            }
        }
    });
    if let Err(e) = spawned {
        log::warn!("notifications: the thread did not start: {e}");
    }
    let quit = tx.clone();
    Watch {
        tx,
        _end: Subscription::new(move || {
            let _ = quit.send(Msg::Quit);
        }),
    }
}

/// The made-up reading of `RUSTYFILES_TOASTS_FAKE`.
fn fake_snapshot(f: Fake, list: &[Toast]) -> Snapshot {
    match f {
        Fake::Many | Fake::Arriving => Snapshot { access: Access::Granted, toasts: list.to_vec(), remove_refused: false },
        Fake::Empty => Snapshot::empty(Access::Granted),
        Fake::Denied => Snapshot::empty(Access::Denied),
        Fake::NotAsked => Snapshot::empty(Access::NotAsked),
    }
}

/// What Windows says about the user's choice. Never asks.
fn raw_access(l: &UserNotificationListener) -> RawAccess {
    match l.GetAccessStatus() {
        Ok(s) if s == UserNotificationListenerAccessStatus::Allowed => RawAccess::Allowed,
        Ok(s) if s == UserNotificationListenerAccessStatus::Denied => RawAccess::Denied,
        Ok(_) => RawAccess::Unspecified,
        Err(_) => RawAccess::Failed,
    }
}

/// One reading of the list. Blocks for the few milliseconds the call takes (this thread is not the UI's). `None` when the list could
/// not be had this time although access is granted (a passing error of Windows' notification service): that is not an empty list.
fn read(listener: Option<&UserNotificationListener>) -> Option<Snapshot> {
    let Some(l) = listener else { return Some(Snapshot::empty(Access::Unavailable)) };
    let access = access_of(raw_access(l));
    if !access.may_read() {
        return Some(Snapshot::empty(access));
    }
    if let Some(toasts) = super::store::read() {
        return Some(Snapshot { access, toasts, remove_refused: false });
    }
    log::debug!("notifications: Windows' database could not be read; asking Windows for the list");
    let list = l.GetNotificationsAsync(NotificationKinds::Toast).ok().and_then(|op| op.join().ok())?;
    let n = list.Size().unwrap_or(0);
    let items: Vec<UserNotification> = (0..n).filter_map(|i| list.GetAt(i).ok()).collect();
    let workers = super::read_worker_count(items.len());
    let toasts = if workers <= 1 {
        items.iter().filter_map(read_toast).collect()
    } else {
        // Fan out per-item WinRT metadata reads (notably `AppInfo`) across bounded MTA threads (issue 5190).
        let chunk_size = items.len().div_ceil(workers);
        std::thread::scope(|scope| {
            let handles: Vec<_> = items
                .chunks(chunk_size)
                .map(|chunk| {
                    scope.spawn(move || {
                        init_mta();
                        chunk.iter().filter_map(read_toast).collect::<Vec<_>>()
                    })
                })
                .collect();
            let mut out = Vec::with_capacity(items.len());
            for h in handles {
                if let Ok(part) = h.join() {
                    out.extend(part);
                }
            }
            out
        })
    };
    Some(Snapshot { access, toasts, remove_refused: false })
}

fn read_toast(n: &UserNotification) -> Option<Toast> {
    let id = n.Id().ok()?;
    // (0 = Windows did not say; the panel shows no age for it)
    let created = n.CreationTime().map(|t| unix_from_ticks(t.UniversalTime)).unwrap_or(0).max(0);
    // (the package's full name: what a text that came as a reference is looked up in, `restext.rs`; empty for a program without one)
    let (app_id, mut app, package) = match n.AppInfo() {
        Ok(info) => (
            info.AppUserModelId().map(|s| s.to_string()).unwrap_or_default(),
            info.DisplayInfo().and_then(|d| d.DisplayName()).map(|s| s.to_string()).unwrap_or_default(),
            info.Package().and_then(|p| p.Id()).and_then(|id| id.FullName()).map(|s| s.to_string()).unwrap_or_default(),
        ),
        Err(_) => (String::new(), String::new(), String::new()),
    };
    // a name that came as a reference into the app's own texts is looked up; one that nothing answers falls to the name below
    if super::restext::is_reference(&app) {
        app = super::restext::real(app, &package).unwrap_or_default();
    }
    if app.trim().is_empty() {
        app = crate::sysstatus::media::app_name(&app_id);
    }
    let texts: Vec<String> = n
        .Notification()
        .and_then(|x| x.Visual())
        .and_then(|v| v.GetBinding(&HSTRING::from("ToastGeneric")))
        .and_then(|b| b.GetTextElements())
        .map(|elements| {
            let count = elements.Size().unwrap_or(0);
            // (a text that is a reference, `ms-resource:TimerDoneText`, becomes its words; one that nothing answers is left out)
            (0..count).filter_map(|i| elements.GetAt(i).ok()).filter_map(|t| t.Text().ok()).filter_map(|s| super::restext::real(s.to_string(), &package)).collect()
        })
        .unwrap_or_default();
    let (title, body) = super::toast_texts(texts)?;
    Some(Toast { id, app_id, app, title, body, created })
}

/// Whether a toast has at least one readable text element after trimming and `ms-resource:` lookup (issue 5189).
/// Package metadata is queried lazily only when a text element is actually a resource reference.
fn has_visible_text(n: &UserNotification) -> bool {
    let Ok(elements) = n
        .Notification()
        .and_then(|x| x.Visual())
        .and_then(|v| v.GetBinding(&HSTRING::from("ToastGeneric")))
        .and_then(|b| b.GetTextElements())
    else {
        return false;
    };
    let count = elements.Size().unwrap_or(0);
    let mut package: Option<String> = None;
    for i in 0..count {
        let Ok(raw) = elements.GetAt(i).and_then(|t| t.Text()) else { continue };
        let s = raw.to_string();
        if s.trim().is_empty() {
            continue;
        }
        if !super::restext::is_reference(&s) {
            return true;
        }
        let pkg = package.get_or_insert_with(|| {
            n.AppInfo()
                .and_then(|info| info.Package())
                .and_then(|p| p.Id())
                .and_then(|id| id.FullName())
                .map(|s| s.to_string())
                .unwrap_or_default()
        });
        if super::restext::real(s, pkg).is_some_and(|r| !r.trim().is_empty()) {
            return true;
        }
    }
    false
}

/// The number of notifications in the list, for the bell's dot, read once on the calling thread (a worker; it starts COM as MTA).
/// `None` when the list cannot be read; `Some((access, n))` otherwise. The notifications themselves are dropped at once.
pub fn count_now() -> Option<(Access, usize)> {
    if let Some(f) = fake_from_env() {
        let s = fake_snapshot(f, &fake_toasts(now_unix()));
        return Some((s.access, s.toasts.len()));
    }
    init_mta();
    let l = UserNotificationListener::Current().ok()?;
    let access = access_of(raw_access(&l));
    if !access.may_read() {
        return Some((access, 0));
    }
    if let Some(count) = super::store::count() {
        return Some((access, count));
    }
    let list = l.GetNotificationsAsync(NotificationKinds::Toast).ok()?.join().ok()?;
    let n = list.Size().ok()?;
    // The panel leaves out an item it cannot read, cannot get a number for, or that has no visible text.
    // The badge counts those same items and no others so the two cannot disagree (issues 4843, 5189).
    Some((access, readable_count((0..n).map(|i| list.GetAt(i).ok().filter(has_visible_text).and_then(|item| item.Id().ok())))))
}

/// Removes a single notification from Windows' list on the calling worker thread (starting COM as MTA).
/// Used after a clicked notification's activation has run so its payload can still be read first (issues 6479, 6481).
pub fn remove_one(id: u32) {
    if fake_from_env().is_some() {
        return;
    }
    init_mta();
    let Ok(l) = UserNotificationListener::Current() else { return };
    if let Err(e) = l.RemoveNotification(id) {
        let code = e.code().0;
        if code != HR_NOT_FOUND {
            log::warn!("notifications: RemoveNotification({id}) failed: {code:#010x}");
        }
    }
}
