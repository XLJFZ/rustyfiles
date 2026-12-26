//! The choices of the "Filter by" strip beside its name box: the type of a file, when it was changed, its size and its tags. They hold
//! for the tab until they are taken back or the strip is closed, from folder to folder; folders are always shown, so that one can go on
//! through them.

use std::collections::BTreeSet;
use std::sync::Arc;

use gpui::prelude::FluentBuilder;
use gpui::*;
use rf_core::Location;
use rf_core::entry::{Picks, Tagged};
use rf_ui::tokens::icon;
use rf_ui::{Icon, IconName as L, h_flex};

use super::Workspace;
use crate::fluent_menu::{Item, Menu, MenuIcon};
use crate::folder_view::{RecentSize, RecentWhen};
use crate::icons::{Category, KNOWN_EXTS, category_for_ext};
use crate::t;
use crate::theme::{self, Palette};

/// Tags shown as dots in the strip; more would push the rest out of it.
const TAGS_SHOWN: usize = 12;
/// The types that are 3D models: the icons' categories do not know them, and take some for text.
const MODEL_EXTS: &[&str] = &[
    "glb", "gltf", "fbx", "obj", "stl", "ply", "step", "stp", "iges", "igs", "brep", "dae", "3ds", "3mf", "off", "usd", "usda", "usdc", "usdz", "abc", "wrl",
    "vrml", "blend", "drc", "splat", "spz",
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum FileType {
    Picture,
    Video,
    Sound,
    Model,
    Document,
}

impl FileType {
    const ALL: [Self; 5] = [Self::Picture, Self::Video, Self::Sound, Self::Model, Self::Document];

    fn look(self) -> (L, &'static str) {
        match self {
            Self::Picture => (L::Image, t!("Resimler")),
            Self::Video => (L::FileVideoCamera, t!("Videolar")),
            Self::Sound => (L::Music, t!("Sesler")),
            Self::Model => (L::Package, t!("3B modeller")),
            Self::Document => (L::FileText, t!("Belgeler")),
        }
    }

    fn has(self, ext: &str) -> bool {
        let model = MODEL_EXTS.contains(&ext);
        match self {
            Self::Model => model,
            Self::Picture => !model && category_for_ext(ext) == Category::Image,
            Self::Video => category_for_ext(ext) == Category::Video,
            Self::Sound => category_for_ext(ext) == Category::Audio,
            Self::Document => !model && matches!(category_for_ext(ext), Category::Document | Category::Spreadsheet | Category::Pdf | Category::Text),
        }
    }
}

/// What a tab's strip was set to.
#[derive(Clone, Default, PartialEq, Debug)]
pub(crate) struct Choices {
    types: Vec<FileType>,
    when: RecentWhen,
    /// The oldest time `when` stands for, taken when it was chosen: the list does not change by itself while it is looked at.
    since_ms: Option<i64>,
    size: RecentSize,
    tags: Vec<u32>,
}

impl Choices {
    /// The choices as the list's filter understands them, for the list of `location`.
    fn picks(&self, location: &Location, tags: &rf_core::tags::TagStore) -> Picks {
        let exts = if self.types.is_empty() { BTreeSet::new() } else { self.exts() };
        let tagged = (!self.tags.is_empty()).then(|| self.tagged(location, tags));
        Picks { exts, since_ms: self.since_ms, sizes: self.size.range(), tagged }
    }

    /// A folder's own files are told by their names; the results of a search, a tag's page and the like come from many folders.
    fn tagged(&self, location: &Location, tags: &rf_core::tags::TagStore) -> Tagged {
        if let Location::Path(dir) = location {
            let chosen = tags.tagged_in(dir).filter(|item| item.tags.iter().any(|id| self.tags.contains(id)));
            return Tagged::Names(Arc::new(chosen.filter_map(|item| item.path.file_name().map(|n| n.to_string_lossy().to_lowercase())).collect()));
        }
        let paths = self.tags.iter().flat_map(|id| tags.paths_with(*id));
        Tagged::Paths(Arc::new(paths.map(|p| rf_core::navtree::norm(&p)).collect()))
    }

    fn exts(&self) -> BTreeSet<String> {
        let known = KNOWN_EXTS.iter().chain(MODEL_EXTS);
        known.filter(|e| self.types.iter().any(|t| t.has(e))).map(|e| e.to_string()).collect()
    }

    fn choose_when(&mut self, when: RecentWhen, now_ms: i64) {
        self.when = when;
        self.since_ms = when.span_ms().map(|span| now_ms - span);
    }
}

fn toggle<T: PartialEq>(list: &mut Vec<T>, item: T) {
    match list.iter().position(|x| *x == item) {
        Some(i) => {
            list.remove(i);
        }
        None => list.push(item),
    }
}

impl Workspace {
    fn choose(&mut self, f: impl FnOnce(&mut Choices), cx: &mut Context<Self>) {
        self.active_tab().clone().update(cx, |v, _| f(&mut v.choices));
        cx.notify();
    }

    /// Hands the tab's choices to its list. Called with each drawing of the strip: the folder, the tab and the tags change without it.
    pub(super) fn apply_choices(&mut self, cx: &mut Context<Self>) {
        let tab = self.active_tab().clone();
        let made_for = {
            let v = tab.read(cx);
            (v.choices.clone(), v.location().clone())
        };
        // (the tagged files are gone through only when something changed, not with each drawing)
        if tab.read(cx).picks_made_for.as_ref() == Some(&made_for) {
            return;
        }
        let picks = made_for.0.picks(&made_for.1, &cx.global::<crate::tags::Tags>().0);
        tab.update(cx, |v, cx| {
            v.set_picks(picks, cx);
            v.picks_made_for = Some(made_for);
        });
    }

    /// The strip closed: every tab shows all its files again.
    pub(super) fn clear_choices(&mut self, cx: &mut Context<Self>) {
        let views: Vec<_> = self.tabs.iter().flat_map(|t| [Some(t.left.clone()), t.right.clone()]).flatten().collect();
        for view in views {
            view.update(cx, |v, cx| {
                v.choices = Choices::default();
                v.picks_made_for = None;
                v.set_picks(Picks::default(), cx);
            });
        }
    }

    pub(super) fn render_choices(&mut self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let now = self.active_tab().read(cx).choices.clone();
        let mut row = h_flex().flex_wrap().gap_1().items_center();
        for (i, kind) in FileType::ALL.into_iter().enumerate() {
            let (sign, name) = kind.look();
            let on = now.types.contains(&kind);
            let button = chip(("filter-type", i).into(), name, on, p, cx).child(Icon::new(sign).size(icon::MD).text_color(if on { p.accent } else { p.text_secondary }));
            row = row.child(button.on_click(cx.listener(move |this, _, _, cx| this.choose(|c| toggle(&mut c.types, kind), cx))));
        }
        row = row.child(divider(p));
        let when_on = now.when != RecentWhen::Any;
        row = row.child(
            menu_chip("filter-when", L::CalendarDays, t!("Değiştirme tarihi"), when_on.then(|| now.when.label()), p, cx)
                .on_click(cx.listener(|this, _, window, cx| this.when_menu(window, cx))),
        );
        let size_on = now.size != RecentSize::Any;
        row = row.child(
            menu_chip("filter-size", L::HardDrive, t!("Boyut"), size_on.then(|| now.size.label()), p, cx).on_click(cx.listener(|this, _, window, cx| this.size_menu(window, cx))),
        );
        let tags: Vec<_> = cx.global::<crate::tags::Tags>().0.defs.iter().take(TAGS_SHOWN).cloned().collect();
        if !tags.is_empty() {
            row = row.child(divider(p));
        }
        for tag in tags {
            let on = now.tags.contains(&tag.id);
            let dot = div().size(px(12.)).rounded_full().bg(crate::tags::color(tag.color));
            let id = tag.id;
            row = row.child(
                chip(("filter-tag", id as usize).into(), crate::i18n::td(&tag.name), on, p, cx)
                    .child(dot)
                    .on_click(cx.listener(move |this, _, _, cx| this.choose(|c| toggle(&mut c.tags, id), cx))),
            );
        }
        let clear = (now != Choices::default()).then(|| {
            chip("filter-clear".into(), t!("Temizle"), false, p, cx)
                .child(Icon::new(L::X).size(icon::SM).text_color(p.text_secondary))
                .on_click(cx.listener(|this, _, _, cx| this.choose(|c| *c = Choices::default(), cx)))
        });
        row.children(clear).into_any_element()
    }

    fn when_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.active_tab().read(cx).choices.when;
        let me = cx.entity().downgrade();
        let items = RecentWhen::ALL.into_iter().map(|when| {
            let me = me.clone();
            Item::action(when.label(), MenuIcon::None, move |_, cx| {
                let at = chrono::Utc::now().timestamp_millis();
                let _ = me.update(cx, |ws, cx| ws.choose(|c| c.choose_when(when, at), cx));
            })
            .checked(when == now)
        });
        let menu = Menu { quick: Vec::new(), items: items.collect() };
        crate::fluent_menu::show_context(menu, window.mouse_position(), window, cx);
    }

    fn size_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.active_tab().read(cx).choices.size;
        let me = cx.entity().downgrade();
        let items = RecentSize::ALL.into_iter().map(|size| {
            let me = me.clone();
            Item::action(size.label(), MenuIcon::None, move |_, cx| {
                let _ = me.update(cx, |ws, cx| ws.choose(|c| c.size = size, cx));
            })
            .checked(size == now)
        });
        let menu = Menu { quick: Vec::new(), items: items.collect() };
        crate::fluent_menu::show_context(menu, window.mouse_position(), window, cx);
    }
}

fn divider(p: &Palette) -> Div {
    div().w(px(1.)).h(px(18.)).mx_1().bg(p.divider)
}

fn chip(id: ElementId, name: impl Into<SharedString>, on: bool, p: &Palette, cx: &App) -> Stateful<Div> {
    let name = name.into();
    let hover = p.hover;
    h_flex()
        .id(id)
        .role(Role::Button)
        .aria_label(name.clone())
        .h(px(28.))
        .min_w(px(28.))
        .px_1p5()
        .gap_1p5()
        .items_center()
        .justify_center()
        .rounded(theme::RADIUS_SM)
        .border_1()
        .border_color(if on { p.accent } else { gpui::transparent_black() })
        .when(on, |d| d.bg(p.selection))
        .hover(move |d| d.bg(hover))
        // (an open menu is not covered by the name of its button)
        .when(!crate::fluent_menu::is_open(cx), |d| d.tooltip(move |_, cx| rf_ui::tooltip::text(&name, cx)))
}

/// A chip that opens a menu; it says what was chosen there.
fn menu_chip(id: &'static str, sign: L, name: &'static str, chosen: Option<&'static str>, p: &Palette, cx: &App) -> Stateful<Div> {
    let on = chosen.is_some();
    chip(id.into(), name, on, p, cx)
        .child(Icon::new(sign).size(icon::MD).text_color(if on { p.accent } else { p.text_secondary }))
        .when_some(chosen, |d, text| d.child(div().text_xs().child(text)))
        .child(Icon::new(L::ChevronDown).size(icon::XS).text_color(p.text_tertiary))
}

#[cfg(test)]
mod tests {
    use super::{Choices, FileType};
    use crate::folder_view::{RecentSize, RecentWhen};
    use rf_core::{Entry, EntryKind, Location, entry::Filter};

    fn kept(choices: &Choices, tags: &rf_core::tags::TagStore, name: &str, size: u64, modified: i64) -> bool {
        let filter = Filter { picks: choices.picks(&Location::Path("C:\\a".into()), tags), ..Default::default() };
        filter.accepts(&Entry::new(name, EntryKind::File, size, modified, 0, 0))
    }

    #[test]
    fn types_add_up_and_the_other_choices_narrow() {
        let none = rf_core::tags::TagStore::default();
        let mut c = Choices { types: vec![FileType::Sound, FileType::Model], ..Default::default() };
        assert!(kept(&c, &none, "a.wav", 1, 0) && kept(&c, &none, "a.FBX", 1, 0) && kept(&c, &none, "a.step", 1, 0));
        assert!(!kept(&c, &none, "a.png", 1, 0));
        c.size = RecentSize::Large;
        assert!(!kept(&c, &none, "a.wav", 1, 0) && kept(&c, &none, "a.wav", 200 << 20, 0));
        c.choose_when(RecentWhen::Day, 100_000_000);
        assert!(!kept(&c, &none, "a.wav", 200 << 20, 1_000) && kept(&c, &none, "a.wav", 200 << 20, 99_000_000));
        c.choose_when(RecentWhen::Any, 100_000_000);
        assert!(kept(&c, &none, "a.wav", 200 << 20, 1_000));
    }

    #[test]
    fn a_tag_counts_for_the_file_in_this_folder() {
        let mut tags = rf_core::tags::TagStore::default();
        let id = tags.add("Good", 0xFF0000);
        tags.toggle(&["C:\\a\\One.wav".into(), "C:\\b\\two.wav".into()], id);
        let c = Choices { tags: vec![id], ..Default::default() };
        assert!(kept(&c, &tags, "One.wav", 1, 0));
        assert!(!kept(&c, &tags, "two.wav", 1, 0));
    }

    #[test]
    fn a_tag_counts_in_every_folder_of_a_search() {
        let mut tags = rf_core::tags::TagStore::default();
        let id = tags.add("Good", 0xFF0000);
        tags.toggle(&["C:\\a\\deep\\One.wav".into()], id);
        let c = Choices { tags: vec![id], ..Default::default() };
        let picks = c.picks(&Location::Search { root: "C:\\a".into(), query: "one".into() }, &tags);
        let paths = picks.tagged_paths().expect("compared by path");
        assert!(paths.contains(&rf_core::navtree::norm("c:\\A\\deep\\one.wav".as_ref())));
        assert!(!paths.contains(&rf_core::navtree::norm("C:\\a\\other\\One.wav".as_ref())), "a file of the same name without the tag");
    }
}
