//! Settings -> Dock: the cards for the sizes that may differ from the Dock's own: the left and right side islands', and the Dock's
//! on the other monitors.
//!
//! Each carries a slider (50%-150% in 5% steps, matching `size_slider.rs`) with a compact "same as" switch directly beneath it:
//! when the switch is on (default), the slider is frozen and non-interactive so the size follows the main Dock size.

use std::rc::Rc;

use rf_ui::IconName as L;
use gpui::*;
use rf_ui::{FluentBuilder as _, h_flex, v_flex};
use rf_win::dock::size_live as live;

use crate::settings::{self, Settings};
use crate::settings_view::{SliderDefault, SliderSpec, button, card as setting_card, hg_focus, slider_dragged, slider_frozen, slider_with_default, switch};
use crate::t;
use crate::theme::Palette;

/// Slider IDs (0..=4 are HyperGlass, 5 is `dock_size`, 7 is `dock_opacity`).
const ID_SIDE_SIZE: usize = 6;
const ID_OTHER_SIZE: usize = 8;

const MIN_PCT: u8 = (live::MIN / 10) as u8;
const MAX_PCT: u8 = (live::MAX / 10) as u8;
const STEP_PCT: u8 = (live::STEP / 10) as u8;
/// What "Sıfırla" and a double click on the slider go back to.
const USUAL_PCT: u8 = 100;

fn pct_to_pos(val: u8) -> u8 {
    let clamped = val.clamp(MIN_PCT, MAX_PCT);
    ((clamped - MIN_PCT) + STEP_PCT / 2) / STEP_PCT
}

fn pos_to_pct(pos: u8) -> u8 {
    (MIN_PCT + pos.saturating_mul(STEP_PCT)).min(MAX_PCT)
}

/// One size that follows the Dock's own until its switch is turned off.
#[derive(Clone, Copy)]
struct Follower {
    slider: usize,
    reset_id: &'static str,
    switch_id: &'static str,
    title: &'static str,
    desc: &'static str,
    same_label: &'static str,
    same: fn(&Settings) -> bool,
    set_same: fn(&mut Settings, bool),
    size: fn(&Settings) -> u8,
    set_size: fn(&mut Settings, u8),
}

fn side() -> Follower {
    Follower {
        slider: ID_SIDE_SIZE,
        reset_id: "dock-side-size-reset",
        switch_id: "dock-side-same",
        title: t!("Yan ada boyutu"),
        desc: t!("Sol ve sağ adaların boyutunu Dock'tan bağımsız olarak ayarlayın."),
        same_label: t!("Dock ile aynı"),
        same: |s| s.dock_side_same,
        set_same: |s, v| s.dock_side_same = v,
        size: |s| s.dock_side_size,
        set_size: |s, v| s.dock_side_size = v,
    }
}

fn other_monitors() -> Follower {
    Follower {
        slider: ID_OTHER_SIZE,
        reset_id: "dock-other-size-reset",
        switch_id: "dock-other-same",
        title: t!("Diğer ekranlarda Dock boyutu"),
        desc: t!("Ana ekran dışındaki ekranlardaki Dock'un boyutunu ayrıca ayarlayın."),
        same_label: t!("Ana ekranla aynı"),
        same: |s| s.dock_other_same,
        set_same: |s, v| s.dock_other_same = v,
        size: |s| s.dock_other_size,
        set_size: |s, v| s.dock_other_size = v,
    }
}

fn shown_pct(s: &Settings, f: Follower) -> u8 {
    if (f.same)(s) {
        ((u32::from(s.dock_size.permille()) + 5) / 10).clamp(u32::from(MIN_PCT), u32::from(MAX_PCT)) as u8
    } else {
        (f.size)(s).clamp(MIN_PCT, MAX_PCT)
    }
}

/// Renders the "Side islands size" card and the other monitors' size card on the Dock settings page (directly below `Dock size`).
pub(crate) fn card(p: &Palette, s: &Settings, cx: &mut App) -> AnyElement {
    let side = follower_card(p, s, side(), cx);
    let other = follower_card(p, s, other_monitors(), cx);
    v_flex().w_full().gap_2().child(side).child(other).into_any_element()
}

fn follower_card(p: &Palette, s: &Settings, f: Follower, cx: &mut App) -> AnyElement {
    let live_dock = s.dock_enabled;
    let same = (f.same)(s);
    let slider_live = live_dock && !same;
    let pct = shown_pct(s, f);
    let pos = pct_to_pos(pct);

    let track = if slider_live {
        let focus = hg_focus(cx, f.slider);
        let dragging = slider_dragged(cx, f.slider);
        let spec = SliderSpec {
            id: f.slider,
            max: live::POSITIONS,
            big: 4,
            get: Rc::new(move |cx| pct_to_pos((f.size)(cx.global::<Settings>()))),
            apply: Rc::new(move |pos, cx| {
                let next = pos_to_pct(pos);
                if (f.size)(cx.global::<Settings>()) != next {
                    settings::update_live(cx, move |s| (f.set_size)(s, next));
                }
            }),
            release: Some(Rc::new(|cx| settings::update(cx, |_| {}))),
        };
        let usual = SliderDefault { at: pct_to_pos(USUAL_PCT), words: crate::i18n::pct(f32::from(USUAL_PCT)).to_string(), back: None };
        slider_with_default(spec, Some(usual), p, pos, focus, dragging)
    } else {
        slider_frozen(p, pos, live::POSITIONS)
    };

    let reset_btn: AnyElement = if slider_live {
        button(f.reset_id, p, t!("Sıfırla"), move |_, cx| {
            if (f.size)(cx.global::<Settings>()) != USUAL_PCT {
                settings::update(cx, move |s| (f.set_size)(s, USUAL_PCT));
            }
        })
    } else {
        div()
            .h(px(30.))
            .px_3()
            .flex()
            .items_center()
            .rounded(crate::theme::RADIUS_SM)
            .border_1()
            .border_color(p.border)
            .text_sm()
            .text_color(p.text_secondary)
            .opacity(0.45)
            .child(t!("Sıfırla"))
            .into_any_element()
    };

    let next_same = !same;
    let same_toggle: AnyElement = if live_dock {
        switch(f.switch_id, p, same, move |_, cx| settings::update(cx, move |s| (f.set_same)(s, next_same)))
    } else {
        div().opacity(0.45).child(switch(f.switch_id, p, same, |_, _| {})).into_any_element()
    };

    let control = v_flex()
        .gap_1p5()
        .items_end()
        .child(
            h_flex()
                .gap_3()
                .items_center()
                .child(track)
                .child(
                    div()
                        .w(px(44.))
                        .flex_shrink_0()
                        .text_right()
                        .text_sm()
                        .text_color(p.text_secondary)
                        .when(!slider_live, |d| d.opacity(0.5))
                        .child(crate::i18n::pct(f32::from(pct))),
                )
                .child(reset_btn),
        )
        .child(
            h_flex()
                .gap_2()
                .items_center()
                .child(div().text_xs().text_color(p.text_secondary).child(f.same_label))
                .child(same_toggle),
        )
        .into_any_element();

    let el = setting_card(p, L::Maximize, f.title, Some(f.desc), control);
    if live_dock {
        el
    } else {
        div().opacity(0.55).child(el).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{ID_OTHER_SIZE, ID_SIDE_SIZE, pct_to_pos, pos_to_pct};

    #[test]
    fn slider_id_is_after_dock_size() {
        assert!(ID_SIDE_SIZE > super::super::size_slider::SLIDER_ID);
        assert!(ID_OTHER_SIZE > super::super::size_slider::SLIDER_ID && ID_OTHER_SIZE != ID_SIDE_SIZE);
    }

    #[test]
    fn side_size_slider_positions_round_trip() {
        for pct in (super::MIN_PCT..=super::MAX_PCT).step_by(usize::from(super::STEP_PCT)) {
            let pos = pct_to_pos(pct);
            assert_eq!(pos_to_pct(pos), pct);
        }
        assert_eq!(pct_to_pos(super::MAX_PCT), super::live::POSITIONS);
        // what a double click gives back is the settings' own default
        let d = crate::settings::Settings::default();
        assert_eq!((d.dock_side_size, d.dock_other_size), (super::USUAL_PCT, super::USUAL_PCT));
        assert_eq!(pos_to_pct(pct_to_pos(super::USUAL_PCT)), super::USUAL_PCT);
    }
}
