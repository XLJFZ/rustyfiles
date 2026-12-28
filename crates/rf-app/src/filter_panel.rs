//! Every choice of the "Filter by" strip in one panel that stays open while they are ticked. The strip has the usual ones as buttons;
//! here are the single extensions of the folder too, and how the choices count: hidden instead of shown, every tag instead of any.

use std::collections::HashMap;
use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::*;
use rf_core::Entry;
use rf_ui::tokens::icon;
use rf_ui::{Icon, IconName as L, h_flex, v_flex};

use super::{Choices, FileType, SizeStep, When, chip, toggle};
use crate::t;
use crate::theme::{self, Palette};
use crate::workspace::Workspace;

const WIDTH: f32 = 420.;
/// Extensions offered: those most files of the folder have.
const EXTS_SHOWN: usize = 30;
/// A list of chips taller than this scrolls.
const CHIPS_HIGH: f32 = 104.;

impl Workspace {
    pub(super) fn panel_button(&self, now: &Choices, p: &Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = now.has_panel_choices();
        chip("filter-panel".into(), t!("Tüm filtreler"), on, p, cx)
            .child(Icon::new(L::SlidersHorizontal).size(icon::MD).text_color(if on { p.accent } else { p.text_secondary }))
            .on_click(cx.listener(|_, _, window, cx| {
                let me = cx.entity().downgrade();
                let pos = window.mouse_position() + point(px(0.), px(18.));
                // (opened after this update: its first frame reads this workspace)
                window.defer(cx, move |window, cx| open(me, pos, window, cx));
            }))
    }
}

impl Choices {
    /// Whether something is set that no other button of the strip shows.
    fn has_panel_choices(&self) -> bool {
        let hidden_type = self.types.iter().any(|t| !FileType::ALL[..FileType::IN_STRIP].contains(t));
        hidden_type || !self.exts.is_empty() || self.hide_types || self.by_created || self.all_tags || self.untagged || self.hide_folders
    }
}

fn open(me: WeakEntity<Workspace>, pos: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let body: crate::flyout::Body = Rc::new(move |p, _, cx| {
        let Some(ws) = me.upgrade() else { return div().into_any_element() };
        render(&ws, p, cx)
    });
    crate::flyout::toggle("filter", pos, WIDTH, body, false, window, cx);
}

/// The extensions of these files, those of the most files first; the ones already chosen are always among them.
fn extensions_of(entries: &[Entry], chosen: &std::collections::BTreeSet<String>) -> Vec<String> {
    let mut files: HashMap<&str, usize> = HashMap::new();
    for e in entries.iter().filter(|e| !e.is_dir() && !e.ext.is_empty()) {
        *files.entry(&*e.ext).or_default() += 1;
    }
    let mut found: Vec<(&str, usize)> = files.into_iter().collect();
    found.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    let mut out: Vec<String> = found.into_iter().take(EXTS_SHOWN).map(|(ext, _)| ext.to_string()).collect();
    out.extend(chosen.iter().filter(|ext| !out.contains(ext)).cloned().collect::<Vec<_>>());
    out
}

fn act(me: &WeakEntity<Workspace>, f: impl Fn(&mut Choices) + 'static) -> impl Fn(&mut Window, &mut App) + 'static {
    let me = me.clone();
    move |window, cx| {
        let _ = me.update(cx, |ws, cx| ws.choose(&f, cx));
        window.refresh();
    }
}

fn title(p: &Palette, text: &str) -> Div {
    div().px_4().pt_3().pb_1p5().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(text.to_string())
}

fn chips(id: &'static str) -> Stateful<Div> {
    h_flex().id(id).px_4().gap_1().flex_wrap().max_h(px(CHIPS_HIGH)).overflow_y_scroll()
}

fn pick(id: ElementId, sign: Option<AnyElement>, name: impl Into<SharedString>, on: bool, p: &Palette, run: impl Fn(&mut Window, &mut App) + 'static) -> Stateful<Div> {
    let name = name.into();
    let hover = p.hover;
    h_flex()
        .id(id)
        .role(Role::Button)
        .aria_label(name.clone())
        .h(px(26.))
        .px_2()
        .gap_1p5()
        .items_center()
        .rounded(theme::RADIUS_SM)
        .border_1()
        .border_color(if on { p.accent } else { p.divider })
        .text_xs()
        .when(on, |d| d.bg(p.selection))
        .hover(move |d| d.bg(hover))
        .children(sign)
        .child(name)
        .on_click(move |_, window, cx| run(window, cx))
}

fn switch_row(id: &'static str, name: &str, on: bool, p: &Palette, run: impl Fn(&mut Window, &mut App) + 'static) -> Div {
    h_flex().px_4().h(px(38.)).items_center().child(div().flex_1().text_sm().child(name.to_string())).child(crate::settings_view::switch(id, p, on, run))
}

fn render(ws: &Entity<Workspace>, p: &Palette, cx: &mut App) -> AnyElement {
    let me = ws.downgrade();
    let (now, exts) = {
        let tab = ws.read(cx).active_tab().read(cx);
        (tab.choices.clone(), extensions_of(&tab.entries, &tab.choices.exts))
    };
    let tags = cx.global::<crate::tags::Tags>().0.defs.clone();

    let types = FileType::ALL.into_iter().enumerate().map(|(i, kind)| {
        let (sign, name) = kind.look();
        let on = now.types.contains(&kind);
        let sign = Icon::new(sign).size(icon::SM).text_color(if on { p.accent } else { p.text_secondary }).into_any_element();
        pick(("fp-type", i).into(), Some(sign), name, on, p, act(&me, move |c| toggle(&mut c.types, kind)))
    });
    let ext_chips = exts.iter().enumerate().map(|(i, ext)| {
        let chosen = ext.clone();
        let flip = move |c: &mut Choices| {
            if !c.exts.remove(&chosen) {
                c.exts.insert(chosen.clone());
            }
        };
        pick(("fp-ext", i).into(), None, ext.clone(), now.exts.contains(ext), p, act(&me, flip))
    });
    let whens = When::ALL.into_iter().enumerate().map(|(i, when)| {
        let set = move |c: &mut Choices| c.choose_when(when, chrono::Utc::now().timestamp_millis());
        pick(("fp-when", i).into(), None, when.label(), now.when == when, p, act(&me, set))
    });
    let sizes = SizeStep::ALL
        .into_iter()
        .enumerate()
        .map(|(i, size)| pick(("fp-size", i).into(), None, size.label(), now.sizes.contains(&size), p, act(&me, move |c| toggle(&mut c.sizes, size))));
    let tag_chips = tags.iter().map(|tag| {
        let id = tag.id;
        let dot = div().size(px(10.)).rounded_full().bg(crate::tags::color(tag.color)).into_any_element();
        pick(("fp-tag", id as usize).into(), Some(dot), crate::i18n::td(&tag.name), now.tags.contains(&id), p, act(&me, move |c| c.choose_tag(id)))
    });
    let untagged = pick("fp-untagged".into(), None, t!("Etiketsiz"), now.untagged, p, act(&me, Choices::choose_untagged));

    v_flex()
        .w_full()
        .pb_2()
        .child(
            h_flex().items_center().child(title(p, t!("Tür")).flex_1()).when(now != Choices::default(), |d| {
                d.child(div().pr_4().pt_2().child(pick("fp-clear".into(), None, t!("Temizle"), false, p, act(&me, |c| *c = Choices::default()))))
            }),
        )
        .child(chips("fp-types").children(types))
        .when(!exts.is_empty(), |d| d.child(title(p, t!("Bu klasördeki uzantılar"))).child(chips("fp-exts").children(ext_chips)))
        .child(switch_row("fp-hide-types", t!("Seçilen türleri gizle"), now.hide_types, p, act(&me, |c| c.hide_types = !c.hide_types)))
        .child(title(p, t!("Tarih")))
        .child(chips("fp-whens").children(whens))
        .child(switch_row("fp-created", t!("Oluşturma tarihine göre"), now.by_created, p, act(&me, |c| c.by_created = !c.by_created)))
        .child(title(p, t!("Boyut")))
        .child(chips("fp-sizes").children(sizes))
        .child(title(p, t!("Etiketler")))
        .child(chips("fp-tags").children(tag_chips).child(untagged))
        .child(switch_row("fp-all-tags", t!("Seçilen etiketlerin tümü bulunsun"), now.all_tags, p, act(&me, |c| c.all_tags = !c.all_tags)))
        .child(switch_row("fp-folders", t!("Klasörleri gizle"), now.hide_folders, p, act(&me, |c| c.hide_folders = !c.hide_folders)))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    // (named one by one: `gpui::*` would bring its own `#[test]`)
    use super::extensions_of;
    use rf_core::{Entry, EntryKind};

    #[test]
    fn the_folders_extensions_come_by_how_many_files_have_them() {
        let file = |name: &str| Entry::new(name, EntryKind::File, 1, 0, 0, 0);
        let entries = [file("a.png"), file("b.fbx"), file("c.FBX"), file("none"), Entry::new("d.zip", EntryKind::Dir, 0, 0, 0, 0)];
        assert_eq!(extensions_of(&entries, &Default::default()), ["fbx", "png"]);
        assert_eq!(extensions_of(&entries, &["wav".to_string()].into()), ["fbx", "png", "wav"], "one chosen in another folder can be taken back");
    }
}
