use std::path::PathBuf;

use crate::t;
use super::sidecars::operations::{Operation, Plan, OPERATIONS};

pub(in crate::ctx_menu) fn start(
    raw: PathBuf,
    window: &mut gpui::Window,
    cx: &mut gpui::Context<crate::folder_view::FolderView>,
) {
    use crate::prompt::{self, Button, Kind};
    let title = t!("RAW ve yan dosyalarını birlikte işle");
    let action = prompt::pick_rich_with_default(
        title,
        raw.display().to_string(),
        None,
        vec![(t!("Kopyala").into(), Kind::Normal), (t!("Taşı").into(), Kind::Normal),
             (t!("Yeniden adlandır").into(), Kind::Normal), (t!("İptal").into(), Kind::Normal)],
        3,
        window,
        cx,
    );
    cx.spawn_in(window, async move |view, cx| {
        let operation = match action.await {
            Ok(0) => Operation::Copy,
            Ok(1) => Operation::Move,
            Ok(2) => Operation::Rename,
            _ => return,
        };
        let (tx, rx) = futures::channel::oneshot::channel();
        match operation {
            Operation::Rename => {
                let tx = std::cell::Cell::new(Some(tx));
                let _ = cx.update(|window, cx| {
                    let initial = raw.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                    prompt::show(title, None, Some((initial, t!("Yeni kök ad").into())), vec![
                        Button::new(t!("İleri"), Kind::Primary, move |value, _, _| {
                            if let (Some(tx), Some(value)) = (tx.take(), value) { let _ = tx.send(value); }
                            Ok(())
                        }),
                        Button::new(t!("İptal"), Kind::Normal, |_, _, _| Ok(())),
                    ], window, cx);
                });
            }
            _ => rf_win::sta::run(move |owner| {
                if let Some(path) = rf_win::dialogs::pick(owner, t!("Hedef klasörü seçin"), rf_win::dialogs::Pick::Folder)
                    && let Some(path) = path.to_str()
                {
                    let _ = tx.send(path.to_owned());
                }
            }),
        }
        let Ok(input) = rx.await else { return };
        let checked_raw = raw.clone();
        let checked_input = input.clone();
        let plan = cx.background_executor().spawn(async move { Plan::new(&checked_raw, operation, &checked_input) }).await;
        let plan = match plan {
            Ok(plan) => plan,
            Err(error) => { let _ = cx.update(|window, cx| prompt::notice(title, error, window, cx)); return; }
        };
        let answer = cx.update(|window, cx| prompt::ask(title, plan.summary(), window, cx));
        let Ok(answer) = answer else { return };
        if !answer.await.unwrap_or(false) { return; }
        let result = cx.background_executor().spawn(async move {
            let _guard = OPERATIONS.lock().unwrap_or_else(|e| e.into_inner());
            let current = Plan::new(&raw, operation, &input)?;
            if !current.same_files(&plan) { return Err(t!("Dosya grubu değişti. İşlemi yeniden başlatın.").into()); }
            current.execute()
        }).await;
        let _ = view.update_in(cx, |view, window, cx| {
            view.refresh(cx);
            if let Err(error) = result { prompt::notice(title, error, window, cx); }
        });
    }).detach();
}
