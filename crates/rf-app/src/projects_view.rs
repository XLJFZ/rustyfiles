//! The heading of the pinned folders while projects are on (`crate::projects`): the open project's name, which opens the list of them.
//! A new project is made at once, named after the open folder, with its name ready to be typed over in the heading itself.

use gpui::prelude::FluentBuilder;
use gpui::*;
use rf_ui::input::{InputEvent, InputState};
use rf_ui::tokens::icon;
use rf_ui::{Icon, IconName as L, h_flex};

use super::Workspace;
use crate::fluent_menu::{Item, Menu, MenuIcon};
use crate::projects;
use crate::settings::Settings;
use crate::t;
use crate::theme::{self, Palette};

/// The name box in the heading, and the project it names.
pub(super) struct ProjectNaming {
    project: String,
    input: Entity<InputState>,
    _sub: Subscription,
}

impl Workspace {
    /// Puts the project's name and its menu into `heading`, an empty heading of the sidebar.
    pub(super) fn project_heading(&self, heading: Div, p: &Palette, cx: &mut Context<Self>) -> Div {
        if let Some(naming) = &self.project_naming {
            // (as high as the field needs, in the thin heading of the sidebar that comes out of the rail too)
            return heading.h(gpui::auto()).child(
                div()
                    .flex_1()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                        if ev.keystroke.key == "escape" {
                            cx.stop_propagation();
                            this.project_naming = None;
                            this.focus_active(window, cx);
                            cx.notify();
                        }
                    }))
                    .child(crate::text_menu::input(&naming.input).form(p.hover).h(px(24.))),
            );
        }
        let s = cx.global::<Settings>();
        let open = s.project_open.as_ref().and_then(|n| s.projects.iter().find(|p| p.name == *n));
        let name: SharedString = open.map_or_else(|| t!("Sabitlenenler").into(), |p| p.name.clone().into());
        let color = open.map(|p| crate::tags::color(p.color));
        let hover = p.hover;
        heading.child(
            h_flex()
                .id("sb-project")
                .role(Role::Button)
                .aria_label(name.clone())
                .min_w_0()
                .gap_1p5()
                .items_center()
                .ml(px(-4.))
                // Cancel py_0p5 so the heading keeps the same height and text baseline as when projects are off (issue 6141).
                .my(px(-2.))
                // (the heading spreads what it holds: the name stays at its left, the chevron at its right)
                .mr_auto()
                .px_1()
                .py_0p5()
                .rounded(theme::RADIUS_SM)
                .hover(move |d| d.bg(hover))
                .when(color.is_some(), |d| d.text_color(p.text))
                .when(!crate::fluent_menu::is_open(cx), |d| d.tooltip(|_, cx| rf_ui::tooltip::label(t!("Projeler"), cx)))
                // (a press here is not a press on the heading: it does not fold the section)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.project_menu(window, cx);
                }))
                .on_mouse_down(MouseButton::Right, cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.project_menu(window, cx);
                }))
                .when_some(color, |d, c| d.child(div().size(px(8.)).flex_shrink_0().rounded_full().bg(c)))
                .child(div().min_w_0().whitespace_nowrap().overflow_hidden().text_ellipsis().child(name))
                .child(Icon::new(L::ChevronsUpDown).size(icon::XS).text_color(p.text_tertiary)),
        )
    }

    fn project_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let me = cx.entity().downgrade();
        let s = cx.global::<Settings>();
        let open = s.project_open.as_ref().and_then(|n| s.projects.iter().find(|p| p.name == *n)).cloned();
        let mut items = vec![Item::action(t!("Sabitlenenler"), MenuIcon::Lucide(L::Pin), |_, cx| crate::settings::update(cx, |s| projects::open(s, None))).checked(open.is_none())];
        for project in &s.projects {
            let name = project.name.clone();
            items.push(
                Item::action(name.clone(), MenuIcon::Dot(crate::tags::color(project.color)), move |_, cx| {
                    crate::settings::update(cx, |s| projects::open(s, Some(&name)));
                })
                .checked(open.as_ref().is_some_and(|o| o.name == project.name)),
            );
        }
        items.push(Item::Separator);
        items.push(Item::action(t!("Yeni proje"), MenuIcon::Lucide(L::Plus), {
            let me = me.clone();
            move |window, cx| {
                let _ = me.update(cx, |ws, cx| ws.new_project(window, cx));
            }
        }));
        if let Some(open) = open {
            items.push(Item::action(t!("Yeniden adlandır"), MenuIcon::Lucide(L::Pencil), move |window, cx| {
                let _ = me.update(cx, |ws, cx| ws.name_project(window, cx));
            }));
            items.push(Item::sub(t!("Renk"), MenuIcon::Dot(crate::tags::color(open.color)), color_items(&open.name, open.color)));
            let empty = cx.global::<Settings>().pinned.as_ref().is_none_or(|p| p.is_empty());
            items.push(Item::action(t!("Projeyi kaldır"), MenuIcon::Lucide(L::Trash), move |window, cx| remove(open.name.clone(), empty, window, cx)));
        }
        crate::fluent_menu::show_context(Menu { quick: Vec::new(), items }, window.mouse_position(), window, cx);
    }

    fn new_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let folder = self.active_tab().read(cx).location().path().map(|p| p.to_path_buf());
        let name = folder.as_ref().and_then(|p| p.file_name()).map_or_else(|| t!("Yeni proje").to_string(), |n| n.to_string_lossy().into_owned());
        crate::settings::update(cx, |s| projects::add(s, &name, folder));
        self.name_project(window, cx);
    }

    /// Opens the name box over the open project's name.
    fn name_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(project) = cx.global::<Settings>().project_open.clone() else { return };
        let input = cx.new(|cx| {
            let mut s = InputState::new(window, cx);
            s.set_value(project.clone(), window, cx);
            s.select_all(window, cx);
            s
        });
        let sub = cx.subscribe_in(&input, window, |this, _, ev: &InputEvent, window, cx| match ev {
            InputEvent::PressEnter { .. } => {
                this.take_project_name(cx);
                this.focus_active(window, cx);
            }
            InputEvent::Blur => this.take_project_name(cx),
            _ => {}
        });
        input.update(cx, |s, cx| s.focus(window, cx));
        self.project_naming = Some(ProjectNaming { project, input, _sub: sub });
        cx.notify();
    }

    fn take_project_name(&mut self, cx: &mut Context<Self>) {
        let Some(naming) = self.project_naming.take() else { return };
        let new = naming.input.read(cx).value().to_string();
        if new != naming.project {
            crate::settings::update(cx, |s| projects::rename(s, &naming.project, &new));
        }
        cx.notify();
    }
}

fn color_items(name: &str, now: u32) -> Vec<Item> {
    crate::tags::COLORS
        .iter()
        .map(|(label, color)| {
            let (name, color) = (name.to_string(), *color);
            Item::action(crate::i18n::t(label), MenuIcon::Dot(crate::tags::color(color)), move |_, cx| {
                crate::settings::update(cx, |s| projects::recolor(s, &name, color));
            })
            .checked(color == now)
        })
        .collect()
}

/// Asks first when the project holds folders: its list cannot be brought back.
fn remove(name: String, empty: bool, window: &mut Window, cx: &mut App) {
    if empty {
        crate::settings::update(cx, |s| projects::remove(s, &name));
        return;
    }
    crate::prompt::show(
        t!("Emin misiniz?"),
        Some(format!("{name}\n\n{}", t!("Proje kenar çubuğundan kaldırılır. Klasörleri diskte kalır."))),
        None,
        vec![
            crate::prompt::Button::new(t!("Projeyi kaldır"), crate::prompt::Kind::Danger, move |_, _, cx| {
                crate::settings::update(cx, |s| projects::remove(s, &name));
                Ok(())
            }),
            crate::prompt::Button::cancel(),
        ],
        window,
        cx,
    );
}
