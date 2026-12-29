//! Application windows. The content owns its dialogs and selection, so a
//! window without either pays only for the surface and keyboard navigation.

use gpui::{
    AnyView, AnyWindowHandle, App, AppContext, Bounds, Context, Div, Entity, InteractiveElement, IntoElement,
    KeyBinding, KeyContext, Keystroke, ParentElement, Pixels, Point, Render, Styled, Window, WindowOptions, div,
};
use crate::{Theme, wheel_pan};

#[cfg(any(target_os = "linux", test))]
mod frame;

gpui::actions!(rf_root, [NextStop, PreviousStop]);
const CONTEXT: &str = "RfRoot";

pub(crate) fn bindings() -> [KeyBinding; 2] {
    [
        KeyBinding::new("tab", NextStop, Some(CONTEXT)),
        KeyBinding::new("shift-tab", PreviousStop, Some(CONTEXT)),
    ]
}

pub(crate) fn observe_tab(cx: &mut App) {
    // Without focus GPUI starts dispatch above the surface's key context.
    // One observer covers all these windows and leaves standalone popups alone.
    cx.observe_keystrokes(|event, window, cx| {
        if event.action.is_some() || !is_tab(&event.keystroke) || window.focused(cx).is_some()
            || window.root::<Root>().flatten().is_none() {
            return;
        }
        if event.keystroke.modifiers.shift { window.focus_prev(cx); } else { window.focus_next(cx); }
    }).detach();
}

fn is_tab(key: &Keystroke) -> bool {
    let m = key.modifiers;
    key.key == "tab" && !m.control && !m.alt && !m.platform && !m.function
}

struct Root {
    view: AnyView,
    /// The wheel held to move what is under the pointer.
    hand: wheel_pan::Hand,
    /// The part of the surface that takes the pointer, as last given to the compositor (`None`: all of it).
    #[cfg(any(target_os = "linux", test))]
    input: Option<Bounds<Pixels>>,
}

/// Callers use the window and view before returning to the event loop.
/// The synchronous builder can hand the view back on the stack.
pub fn open<V: Render>(
    options: WindowOptions,
    cx: &mut App,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
) -> gpui::Result<(AnyWindowHandle, Entity<V>)> {
    let mut content = None;
    let handle = cx.open_window_sync(options, |window, cx| {
        let view = build(window, cx);
        content = Some(view.clone());
        cx.new(|_| Root {
            view: view.into(),
            hand: Default::default(),
            #[cfg(any(target_os = "linux", test))]
            input: None,
        })
    })?;
    Ok((handle.into(), content.expect("a successfully opened window has content")))
}

/// Where the content of `window` stands, in the window's coordinates (those of the pointer). With a frame of our own on Linux
/// that is less than `viewport_size`, which counts the shadow around the window too.
pub fn content_bounds(window: &Window) -> Bounds<Pixels> {
    let whole = Bounds::new(Point::default(), window.viewport_size());
    // (only a window of `open` has the frame, and only the frame sets the inset)
    #[cfg(any(target_os = "linux", test))]
    if let gpui::Decorations::Client { tiling } = window.window_decorations() && window.client_inset().is_some() {
        return frame::content(whole, tiling);
    }
    whole
}

/// The part of `window` that takes the pointer: the window as it is seen and the band its edges are resized with, without the rest of
/// the shadow around it.
#[cfg(any(target_os = "linux", test))]
fn input_bounds(window: &Window) -> Bounds<Pixels> {
    let whole = Bounds::new(Point::default(), window.viewport_size());
    if let gpui::Decorations::Client { tiling } = window.window_decorations() && window.client_inset().is_some() {
        return frame::input(whole, tiling);
    }
    whole
}

fn surface(theme: &Theme) -> Div {
    let mut keys = KeyContext::default();
    keys.add(CONTEXT);
    // The view paints its own material and sets its rem size. GPUI mirrors
    // inherited text alignment together with the layout in an RTL window.
    div().key_context(keys)
        .on_action(|_: &NextStop, window, cx| window.focus_next(cx))
        .on_action(|_: &PreviousStop, window, cx| window.focus_prev(cx))
        .font_family(theme.font_family.clone()).text_color(theme.text)
}

#[cfg(any(target_os = "linux", test))]
impl Root {
    /// Leaves clicks and drops on the shadow to the window that is seen there.
    fn take_input_in(&mut self, input: Option<Bounds<Pixels>>, window: &Window) {
        if self.input == input {
            return;
        }
        self.input = input;
        // (the region is committed at once, and in the middle of a resize that would show the old picture at the new size)
        window.on_next_frame(move |window, _| window.set_input_region(input.as_ref().map(std::slice::from_ref)));
    }
}

impl Render for Root {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.global::<Theme>();
        let surface = surface(theme).children(wheel_pan::layer(&self.hand)).child(self.view.clone());
        #[cfg(any(target_os = "linux", test))]
        if let gpui::Decorations::Client { tiling } = _window.window_decorations() {
            // The outer edge has no window fill under its translucent stroke.
            let root = frame::client(surface, tiling, theme.card.blend(theme.border), _window);
            self.take_input_in(Some(input_bounds(_window)), _window);
            return root;
        }
        #[cfg(any(target_os = "linux", test))]
        self.take_input_in(None, _window);
        surface.relative().size_full()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_keeps_its_material_text_size_and_direction() {
        let theme = Theme {
            dark: true, material: crate::look::Material::Mica, card: gpui::black(),
            text: gpui::white(), text_secondary: gpui::white(), border: gpui::black(),
            accent: gpui::blue(), font_family: "Inal Sans".into(), animations: || false,
        };
        let mut root = surface(&theme);
        assert!(root.style().background.is_none());
        let text = root.text_style();
        assert_eq!(text.font_family.as_ref(), Some(&theme.font_family));
        assert_eq!(text.color, Some(theme.text));
        assert!(text.font_size.is_none() && text.text_align.is_none());
    }

    #[test]
    fn unfocused_navigation_leaves_tab_shortcuts_and_typing_alone() {
        for key in ["tab", "shift-tab"] {
            assert!(is_tab(&Keystroke::parse(key).unwrap()));
        }
        for key in ["ctrl-tab", "ctrl-shift-tab", "alt-tab", "cmd-tab", "fn-tab", "a", "enter"] {
            assert!(!is_tab(&Keystroke::parse(key).unwrap()));
        }
    }
}
