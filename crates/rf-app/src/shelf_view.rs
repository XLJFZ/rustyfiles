//! Shelf pane (Files' "Shelf"): collect items from different folders, then copy or move them all
//! into the folder you are in, or clear the shelf. Items are added from the context menu or with
//! Ctrl+Shift+S; the pane opens on its own when something lands on it. Its rows are dragged out as the file list's are.
//!
//! The view only holds the list; the workspace performs the transfer (it knows the active folder).

use std::path::PathBuf;
use std::time::Duration;

use rf_ui::{Icon, IconName as L, tokens::icon};
use gpui::*;
use rf_core::shelf::{Pick, Shelf};
use rf_ui::{FluentBuilder as _, h_flex, v_flex};
use rf_win::fileops::Transfer;

use crate::theme::{self, Palette};

pub enum ShelfEvent {
    /// Copy/move every shelf item into the active folder.
    Transfer(Transfer, Vec<PathBuf>),
    /// Show an item in its folder.
    Reveal(PathBuf),
    Close,
}

impl EventEmitter<ShelfEvent> for ShelfView {}

/// How long after a drag the Shelf looks for the dragged items at their old places, when no copy or move of ours runs. Another
/// program's move ends after the drop, and the drop's own answer does not tell a move from a copy.
const WATCH_AFTER_DRAG: Duration = Duration::from_secs(30);

/// A row pressed and not let go yet: moved far enough it is dragged, else the release may still change what is marked.
struct RowPress {
    origin: Point<Pixels>,
    button: MouseButton,
    path: PathBuf,
    on_release: Option<Pick>,
}

pub struct ShelfView {
    shelf: Shelf,
    press: Option<RowPress>,
    /// A drag of this Shelf's own rows is going on: let go over the Shelf it does nothing.
    dragging: bool,
    _prune: Option<Task<()>>,
}

impl ShelfView {
    pub fn new(_cx: &mut Context<Self>) -> Self {
        Self { shelf: Shelf::default(), press: None, dragging: false, _prune: None }
    }

    pub fn add(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) -> usize {
        let n = self.shelf.add(paths);
        cx.notify();
        n
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.shelf.clear();
        cx.notify();
    }

    /// Drops items that were deleted/moved elsewhere (stats on a background thread).
    pub fn prune(&mut self, cx: &mut Context<Self>) {
        let items = self.shelf.items().to_vec();
        let work = cx.background_spawn(async move { items.into_iter().filter(|p| !p.exists()).collect::<Vec<_>>() });
        self._prune = Some(cx.spawn(async move |this, cx| {
            let gone = work.await;
            let _ = this.update(cx, |v, cx| v.remove_all(&gone, cx));
        }));
    }

    fn row_down(&mut self, path: PathBuf, ev: &MouseDownEvent, cx: &mut Context<Self>) {
        let was = self.shelf.is_selected(&path);
        let ctrl = ev.modifiers.control && ev.button == MouseButton::Left;
        let shift = ev.modifiers.shift && ev.button == MouseButton::Left;
        let mut on_release = None;
        if shift {
            self.shelf.select(&path, Pick::Range);
        } else if ctrl && was {
            // (on the release: the press may be the start of a drag of the marked rows)
            on_release = Some(Pick::Toggle);
        } else if ctrl {
            self.shelf.select(&path, Pick::Toggle);
        } else if !was {
            self.shelf.select(&path, Pick::Only);
        } else if ev.button == MouseButton::Left {
            on_release = Some(Pick::Only);
        }
        self.press = Some(RowPress { origin: ev.position, button: ev.button, path, on_release });
        cx.notify();
    }

    fn row_up(&mut self, cx: &mut Context<Self>) {
        let Some(press) = self.press.take() else { return };
        if let Some(pick) = press.on_release {
            self.shelf.select(&press.path, pick);
            cx.notify();
        }
    }

    fn pointer_moved(&mut self, ev: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(press) = &self.press else { return };
        if ev.pressed_button != Some(press.button) {
            self.press = None;
            return;
        }
        let d = ev.position - press.origin;
        if d.x.abs() + d.y.abs() > px(8.) {
            let grabbed = press.path.clone();
            self.press = None;
            self.drag_out(self.shelf.dragged_with(&grabbed), cx);
        }
    }

    /// Drags `items` out like the file list drags its selection, so every drop target copies or moves them by its usual rules.
    fn drag_out(&mut self, items: Vec<PathBuf>, cx: &mut Context<Self>) {
        // (an archive's entries and a server's files are at no place on a disk: they never "left" it)
        let on_disk = {
            let items = items.clone();
            cx.background_spawn(async move { items.into_iter().filter(|p| p.exists()).collect::<Vec<_>>() })
        };
        let (tx, ended) = futures::channel::oneshot::channel::<()>();
        let done = move || {
            let _ = tx.send(());
        };
        self.dragging = true;
        // (the names are looked at first: `needs_extract` asks the disk, and this is the interface thread)
        if items.iter().any(|p| p.parent().is_some_and(crate::archive_view::is_browsable_path_by_name)) && crate::archive_view::needs_extract(&items) {
            crate::ops::drag_archive_items_out_then(items, done);
        } else {
            crate::ops::drag_paths_out_then(items, done);
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            let _ = ended.await;
            let _ = this.update(cx, |v, cx| {
                v.dragging = false;
                cx.notify();
            });
            let mut left = on_disk.await;
            let began = std::time::Instant::now();
            let mut wait = Duration::from_millis(250);
            // what was moved leaves the Shelf when it is gone from its old place, however long the move takes; a copy stays there
            while !left.is_empty() {
                cx.background_executor().timer(wait).await;
                wait = (wait * 2).min(Duration::from_secs(4));
                let ours_run = cx.update(|cx| cx.try_global::<crate::status_center::OpsGlobal>().is_some_and(|g| g.0.read(cx).running() > 0));
                let (here, gone): (Vec<_>, Vec<_>) = cx.background_spawn(async move { left.into_iter().partition(|p| p.exists()) }).await;
                left = here;
                let told = this.update(cx, |v, cx| v.remove_all(&gone, cx));
                if told.is_err() || (!ours_run && began.elapsed() > WATCH_AFTER_DRAG) {
                    return;
                }
            }
        })
        .detach();
    }

    fn remove_all(&mut self, gone: &[PathBuf], cx: &mut Context<Self>) {
        if gone.is_empty() {
            return;
        }
        for g in gone {
            self.shelf.remove(g);
        }
        cx.notify();
    }

    fn button(id: &'static str, label: &'static str, icon: L, p: &Palette, primary: bool) -> Stateful<Div> {
        rf_ui::a11y::button(h_flex().id(id), label)
            .gap_1()
            .items_center()
            .px_2()
            .py_1()
            .rounded(theme::RADIUS_SM)
            .text_xs()
            .cursor_pointer()
            .when(primary, |d| d.bg(p.accent).text_color(p.accent_text))
            .when(!primary, |d| d.bg(p.hover).hover(|s| s.bg(p.pressed)))
            .child(Icon::new(icon).size(icon::XS))
            .child(label)
    }
}

impl Render for ShelfView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window);
        let items = self.shelf.items().to_vec();
        let empty = items.is_empty();

        let header = h_flex()
            .items_center()
            .justify_between()
            .child(
                h_flex()
                    .gap_1p5()
                    .items_center()
                    .child(Icon::new(L::Inbox).size(icon::SM).text_color(p.accent))
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(crate::t!("Raf")))
                    .when(!empty, |d| d.child(div().text_xs().text_color(p.text_tertiary).child(format!("{}", items.len())))),
            )
            .child(
                rf_ui::a11y::button(div().id("shelf-close"), crate::t!("Kapat"))
                    .size(px(22.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(theme::RADIUS_SM)
                    .cursor_pointer()
                    .hover(|s| s.bg(p.hover))
                    .child(Icon::new(L::X).size(icon::XS))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(ShelfEvent::Close))),
            );

        let body: AnyElement = if empty {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .px_4()
                .text_xs()
                .text_center()
                .text_color(p.text_tertiary)
                // (in a box as wide as the panel: as a bare child of the centring flex row the line kept its full length and ran out of
                // the panel on both sides, issue 81)
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .whitespace_normal()
                        .child(crate::t!("Öğeleri sağ tık → \"Rafa ekle\" (Ctrl+Shift+S) ile buraya toplayın, sonra hepsini istediğiniz klasöre kopyalayın veya taşıyın.")),
                )
                .into_any_element()
        } else {
            let mut list = v_flex().id("shelf-list").flex_1().overflow_y_scroll().gap_0p5().on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                    // (a row's own press is heard before this one)
                    if this.press.is_none() {
                        this.shelf.deselect();
                        cx.notify();
                    }
                }),
            );
            for (i, path) in items.iter().enumerate() {
                let name = rf_core::history::display_name(path);
                let parent = path.parent().map(rf_core::history::display_name).unwrap_or_default();
                let is_dir_guess = path.extension().is_none();
                let reveal = path.clone();
                let remove = path.clone();
                let selected = self.shelf.is_selected(path);
                let (left, right) = (path.clone(), path.clone());
                list = list.child(
                    rf_ui::a11y::list_item(h_flex().id(("shelf-item", i)), name.clone(), selected)
                        .group("shelf-row")
                        .gap_2()
                        .items_center()
                        .px_2()
                        .py_1()
                        .rounded(theme::RADIUS_SM)
                        .when(selected, |d| d.bg(p.selection))
                        .when(!selected, |d| d.hover(|s| s.bg(p.hover)))
                        .cursor_pointer()
                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, ev: &MouseDownEvent, _, cx| this.row_down(left.clone(), ev, cx)))
                        .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, _, cx| this.row_down(right.clone(), ev, cx)))
                        .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, cx| this.row_up(cx)))
                        .on_mouse_up(MouseButton::Right, cx.listener(|this, _: &MouseUpEvent, _, cx| this.row_up(cx)))
                        .on_click(cx.listener(move |_, ev: &ClickEvent, _, cx| {
                            if ev.click_count() >= 2 {
                                cx.emit(ShelfEvent::Reveal(reveal.clone()));
                            }
                        }))
                        .child(
                            Icon::new(if is_dir_guess { L::Folder } else { L::File })
                                .size(icon::MD)
                                .text_color(if is_dir_guess { p.accent } else { p.text_secondary }),
                        )
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .child(crate::rtl::cut_name(div().text_xs().overflow_hidden().whitespace_nowrap(), crate::rtl::display_text(&name)))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(p.text_tertiary)
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .map(|d| crate::rtl::cut_name(d, crate::rtl::display_text(&parent))),
                                ),
                        )
                        .child(
                            rf_ui::a11y::button(div().id(("shelf-rm", i)), crate::t!("Listeden kaldır"))
                                .invisible()
                                .group_hover("shelf-row", |s| s.visible())
                                .size(px(20.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(theme::RADIUS_SM)
                                .hover(|s| s.bg(p.pressed))
                                .child(Icon::new(L::X).size(px(11.)))
                                // (a press here is not one on the row)
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.shelf.remove(&remove);
                                    cx.notify();
                                })),
                        ),
                );
            }
            list.into_any_element()
        };

        let actions = h_flex()
            .gap_1()
            .flex_wrap()
            .child(Self::button("shelf-copy", crate::t!("Buraya kopyala"), L::Copy, &p, true).on_click(cx.listener(|this, _, _, cx| {
                let items = this.shelf.items().to_vec();
                if !items.is_empty() {
                    cx.emit(ShelfEvent::Transfer(Transfer::Copy, items));
                }
            })))
            .child(Self::button("shelf-move", crate::t!("Buraya taşı"), L::FolderInput, &p, false).on_click(cx.listener(|this, _, _, cx| {
                let items = this.shelf.items().to_vec();
                if !items.is_empty() {
                    // the workspace clears the shelf once the move has actually started
                    cx.emit(ShelfEvent::Transfer(Transfer::Move, items));
                }
            })))
            .child(Self::button("shelf-clear", crate::t!("Temizle"), L::Trash, &p, false).on_click(cx.listener(|this, _, _, cx| {
                this.shelf.clear();
                cx.notify();
            })));

        // files and folders dropped here go on the Shelf (issue 454: only the menu and Ctrl+Shift+S put them there); the panel shows
        // it takes them while they are over it
        let drop_fill = p.selection;
        let drop_line = p.accent;
        let me = cx.entity().downgrade();
        v_flex()
            .id("shelf-panel")
            .size_full()
            .gap_2()
            .p_3()
            .rounded(theme::RADIUS)
            .border_1()
            .border_color(gpui::transparent_black())
            .when(!self.dragging, |d| d.drag_over::<ExternalPaths>(move |s, _, _, _| s.bg(drop_fill).border_color(drop_line)))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                if this.dragging {
                    return;
                }
                // (the shelf keeps files that exist; items still inside an archive are extracted first, issue 5819)
                if crate::archive_view::dropped_from_inside(paths.paths()) {
                    let shelf = cx.entity().downgrade();
                    crate::archive_view::extract_dropped(cx, paths.paths().to_vec(), move |real, cx| {
                        let _ = shelf.update(cx, |this, cx| this.add(real, cx));
                    });
                    return;
                }
                let added = this.add(paths.paths().to_vec(), cx);
                log::info!("shelf: {added} dropped item(s) added");
            }))
            // the pointer is followed over the whole window: the first move of a quick drag may already be outside this narrow panel
            .child(
                canvas(
                    |_, _, _| {},
                    move |_, _, window, _| {
                        window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| {
                            if phase == DispatchPhase::Capture {
                                let _ = me.update(cx, |v, cx| v.pointer_moved(ev, cx));
                            }
                        });
                    },
                )
                .absolute()
                .size_0(),
            )
            .child(header)
            .child(body)
            .when(!empty, |d| d.child(actions))
    }
}
