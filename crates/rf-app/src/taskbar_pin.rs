//! Settings > rustyfiles and Windows: rustyfiles' own icon on the taskbar (the work is `rf_win::taskbar_pin`).

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use gpui::*;
use parking_lot::Mutex;
use rf_ui::IconName as L;
use rf_win::taskbar_pin::{self, Pin};

use crate::settings_view::{button, card};
use crate::t;
use crate::theme::Palette;

/// What Windows said last, and when it was asked (`None`: not yet).
static KNOWN: Mutex<(Option<Pin>, Option<Instant>)> = Mutex::new((None, None));
/// Explorer is being asked for it.
static LOOKING: AtomicBool = AtomicBool::new(false);
/// The question is on its way, or in front of the user.
static ASKING: AtomicBool = AtomicBool::new(false);
/// Older than this, the answer is looked for again while the page is drawn: the user may have pinned or unpinned it meanwhile.
const FRESH: Duration = Duration::from_secs(5);

/// The state known now. Explorer is asked on another thread, and the windows are drawn again when it says something else.
fn known(cx: &mut App) -> Option<Pin> {
    let (pin, at) = *KNOWN.lock();
    if at.is_none_or(|at| at.elapsed() > FRESH) && !LOOKING.swap(true, Ordering::Relaxed) {
        cx.spawn(async move |cx| {
            let now = cx.background_executor().spawn(async { taskbar_pin::state() }).await;
            let before = std::mem::replace(&mut *KNOWN.lock(), (Some(now), Some(Instant::now()))).0;
            LOOKING.store(false, Ordering::Relaxed);
            if before != Some(now) {
                cx.update(|cx| cx.refresh_windows());
            }
        })
        .detach();
    }
    pin
}

pub(crate) fn row(p: &Palette, cx: &mut App) -> AnyElement {
    let (pin, asking) = (known(cx), ASKING.load(Ordering::Relaxed));
    let text = match pin {
        Some(Pin::Pinned) => t!("rustyfiles sabitlendi. Kaldırmak için görev çubuğundaki simgesine sağ tıklayın."),
        Some(Pin::Unsupported) => t!("Windows'un bu sürümü bunu size bırakıyor: görev çubuğunda açık rustyfiles penceresinin simgesine sağ tıklayıp “Görev çubuğuna sabitle”yi seçin."),
        _ if asking => t!("Windows'un size sorması bekleniyor…"),
        _ if rf_win::portable::data_dir().is_some() => {
            t!("Windows önce size sorar. Görev çubuğundaki Dosya Gezgini simgesi yine Dosya Gezgini'ni açabilir. Bu taşınabilir kopya Başlat menüsüne de eklenir: Windows yalnızca orada olan programları sabitler.")
        }
        _ => t!("Windows önce size sorar. Görev çubuğundaki Dosya Gezgini simgesi yine Dosya Gezgini'ni açabilir."),
    };
    let control = if pin == Some(Pin::NotPinned) && !asking { button("taskbar-pin", p, t!("Sabitle"), ask) } else { div().into_any_element() };
    card(p, L::Pin, t!("Görev çubuğunda rustyfiles"), Some(text), control)
}

/// The Pin button: Windows is made ready on another thread, then asked on this one, the windows' own (it takes the question from no other).
fn ask(window: &mut Window, cx: &mut App) {
    if ASKING.swap(true, Ordering::Relaxed) {
        return;
    }
    let origin = window.window_handle();
    window.refresh();
    cx.spawn(async move |cx| {
        let ready = cx.background_executor().spawn(async { taskbar_pin::prepare(crate::installer::window_app_id()) }).await;
        let answer = match ready {
            Ok(true) => match taskbar_pin::ask() {
                Ok(answer) => answer.await.map(Some),
                Err(e) => Err(e),
            },
            Ok(false) => Ok(None),
            Err(e) => Err(e),
        };
        ASKING.store(false, Ordering::Relaxed);
        log::info!("taskbar pin: {answer:?} (true: pinned, None: not allowed now)");
        cx.update(|cx| {
            match answer {
                Ok(Some(true)) => KNOWN.lock().0 = Some(Pin::Pinned),
                // (the user said no: nothing to add)
                Ok(Some(false)) => {}
                Ok(None) | Err(_) => {
                    let text = t!("Windows şu anda buna izin vermiyor. Görev çubuğunda açık rustyfiles penceresinin simgesine sağ tıklayıp “Görev çubuğuna sabitle”yi seçin.");
                    let _ = origin.update(cx, |_, window, cx| crate::prompt::notice(t!("Görev çubuğunda rustyfiles"), text.to_string(), window, cx));
                }
            }
            cx.refresh_windows();
        });
    })
    .detach();
}
