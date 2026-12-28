//! The speed beside the right island's network symbol (`dock_network_speed`, off by default): what is received and sent a second, in
//! two short lines. `right.rs` reads it (`RightIsland::follow_speed`) and draws the button; the numbers are `rf_win::sysstatus::netspeed`'s.

use gpui::{AnyElement, App, IntoElement as _, ParentElement as _, Styled as _, div, px};
use rf_ui::{Icon, IconName as L, h_flex, v_flex};
use rf_win::sysstatus::netspeed::Rate;

use super::look::Palette;
use super::plan;
use crate::transfer_view::speed_text;

const KB: u64 = 1024;

/// A speed as the island writes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Texts {
    pub down: String,
    pub up: String,
}

impl Texts {
    pub fn of(rate: Rate) -> Texts {
        Texts { down: text(rate.down), up: text(rate.up) }
    }

    /// The speed in words, for the tooltip.
    pub fn tip(&self) -> String {
        crate::t!("İndirme {down}, yükleme {up}").replace("{down}", &self.down).replace("{up}", &self.up)
    }
}

/// A speed in the app's own size formatting, and "0 KB/s" below a kilobyte: "512 bytes/s" is wider than any other speed, and an idle
/// network is never quite silent, so the line would change every second.
fn text(bytes: u64) -> String {
    let shown = speed_text(bytes.max(KB) as f64);
    match shown.split_once(' ') {
        Some((_, unit)) if bytes < KB => format!("0 {unit}"),
        _ => shown,
    }
}

/// Whether the setting is on.
pub fn on(cx: &App) -> bool {
    cx.try_global::<crate::settings::Settings>().is_some_and(|s| s.dock_network_speed)
}

/// The width of the network button with the speed in it (dock units). It is the widest speed's ("1000 KB/s") whatever the speed is now,
/// so the island does not move with every reading.
pub fn button_width() -> f32 {
    plan::network_speed_button(&text(1000 * KB))
}

/// The two lines, for the place after the network symbol.
pub fn lines(speed: &Texts, pal: Palette, k: f32) -> AnyElement {
    let line = |icon: L, text: &str| {
        h_flex()
            .justify_between()
            .child(Icon::new(icon).size(px(plan::SPEED_ARROW * k)).text_color(pal.text_secondary().hsla()))
            .child(div().whitespace_nowrap().text_size(px(plan::SPEED_SIZE * k)).line_height(px(plan::SPEED_LINE * k)).child(text.to_string()))
    };
    v_flex().flex_1().text_color(pal.text().hsla()).child(line(L::ArrowDown, &speed.down)).child(line(L::ArrowUp, &speed.up)).into_any_element()
}

#[cfg(test)]
mod tests {
    // Explicit imports keep GPUI's test attribute from shadowing #[test].
    use super::{KB, Rate, Texts, text};

    // (the unit's own words are not looked at: another test walks through every interface language at the same time)
    #[test]
    fn a_speed_below_a_kilobyte_is_nought_and_others_are_in_the_apps_sizes() {
        for idle in [0, 1, 512, KB - 1] {
            assert!(text(idle).starts_with("0 "), "{}", text(idle));
        }
        assert!(text(KB).starts_with('1'), "{}", text(KB));
        assert!(text(340 * KB).starts_with("34"), "{}", text(340 * KB));
        assert!(text(0).contains('/'), "a speed, not a size: {}", text(0));
    }

    #[test]
    fn no_speed_is_longer_than_the_one_the_button_is_measured_for() {
        crate::dock_page::while_turkish(|| {
            let widest = text(1000 * KB).chars().count();
            for bytes in (0..40).flat_map(|p| [1u64 << p, (1 << p) * 10 - 1, (1 << p) * 1000 - 1]) {
                assert!(text(bytes).chars().count() <= widest, "{}", text(bytes));
            }
        });
    }

    #[test]
    fn the_tooltip_names_both_directions() {
        crate::dock_page::while_turkish(|| {
            let tip = Texts::of(Rate { down: 5 * KB * KB, up: 0 }).tip();
            // (either decimal mark: another test changes it at the same time)
            assert_eq!(tip.replace("5.00", "5,00"), "İndirme 5,00 MB/sn, yükleme 0 KB/sn");
        });
    }
}
