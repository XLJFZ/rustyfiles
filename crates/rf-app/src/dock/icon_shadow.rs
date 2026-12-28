//! The shadow under an icon on light glass (Settings › Dock, `dock_icon_shadow`, off by default): a white or light grey icon would
//! nearly vanish on it. The layer is made once per icon picture (`rf_win::dock::icon_shadow`), kept next to the picture and given back
//! to the toolkit with it; it is drawn under the icon, centred on it and a little bigger, as opaque as the glass is light.

use std::sync::Arc;

use gpui::*;

use super::look::Palette;

/// How opaque the shadow is on glass with this palette, or `None` when it is not drawn at all (the switch is off, or the glass is dark
/// enough that the shadow would not be seen).
pub fn opacity(pal: Palette, cx: &App) -> Option<f32> {
    let on = cx.try_global::<crate::settings::Settings>().is_some_and(|s| s.dock_icon_shadow);
    (on && pal.mix > 0.01).then_some(pal.mix)
}

/// The shadow layer for `icon`'s picture (BGRA, as the dock's pictures are).
pub fn of(icon: &RenderImage) -> Option<Arc<RenderImage>> {
    let size = icon.size(0);
    let data = icon.as_bytes(0)?.to_vec();
    let icon = rf_win::thumbs::Bgra { width: size.width.0.max(0) as u32, height: size.height.0.max(0) as u32, data };
    super::icons::to_image(rf_win::dock::icon_shadow::shadow(&icon))
}

/// The layer as an element to be put under the icon in a relative parent of the icon's size: it reaches past the parent's edges by the
/// room the layer has around the icon (`rf_win::dock::icon_shadow::margin`), so the shadow of an icon that fills its square is not cut.
pub fn layer(shadow: Arc<RenderImage>, opacity: f32) -> Img {
    let side = shadow.size(0).width.0.max(0) as u32;
    // the room past each edge, as a share of the icon's side (the icon is square, so one share serves both axes)
    let spill = rf_win::dock::icon_shadow::icon_side_of(side).filter(|&icon| icon > 0).map_or(0.0, |icon| (side - icon) as f32 / 2.0 / icon as f32);
    gpui::img(shadow).absolute().top(relative(-spill)).left(relative(-spill)).w(relative(1.0 + 2.0 * spill)).h(relative(1.0 + 2.0 * spill)).opacity(opacity)
}
