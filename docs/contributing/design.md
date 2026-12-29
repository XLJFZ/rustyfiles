# Designing a rustyfiles window

Start with the nearest working control. For a switch, open the [Settings rows](../../crates/rf-app/src/settings_view.rs). For a command, open the [menu](../../crates/rf-app/src/fluent_menu.rs). Keep the same spacing, keyboard behaviour and feedback when the window changes size or theme.

## Paint with the window's palette

Ask [`Palette::for_window`](../../crates/rf-app/src/theme.rs) for the current window. Pass the palette to children. Never fix a colour in a control or decide that dark mode means white text. A [theme folder](../themes.md) can change either side of that pair.

| Part | Use | Avoid |
|---|---|---|
| Frame, sidebar and file area | `window_bg`, `titlebar_bg`, `sidebar_bg`, `content_bg` | An opaque rectangle across every layer |
| Group or control | `card_bg`, `bar_bg`, `address_bar_fill()`, `border` and `divider` | A separate shadow and outline on every row |
| Name, explanation, disabled item | `text`, `text_secondary`, `text_tertiary` | Dimming the entire parent, including its children |
| Interaction | `hover`, `pressed`, `accent` with `accent_text`, `danger` | Using the accent as the only sign of danger or focus |

Windows supplies the accent unless overridden. A theme folder can supply its own colours. Keep the accent for the important action or mark. Use a label as well as colour for an error.

### Layers and glass

- **Mica** is the normal Windows backdrop. The window adds a wash over it. The file area has a second translucent surface. Put a card on that surface once. Stacking the same wash on every child makes a dark block.
- **Mica Alt, Acrylic and Solid** are other backdrop choices. **Black** keeps an opaque black base. The Open/Save window can use `Palette::matte` to keep the other program out of the background. Linux uses the compositor and its own tints.
- **HyperGlass** draws the live background behind the scene. `window_glass()` and `Settings::backdrop_in_use` account for renderer and material support. Without GPU glass, the main window can use Acrylic. Mica falls back to Solid without system materials. Windows 10 can still run HyperGlass. When glass is showing, `glass_washes` adjusts the window and content layers and the sidebar becomes clear.
- **Menus and panels** resolve their surface separately. Follow `theme::popup` and [`Material::resolve`](../../crates/rf-ui/src/look.rs). Automatic can use a card for the Explorer look, glass over a glass owner, Acrylic where available or a plain surface. Keep a visible edge on the fallback.
- **Dock islands** have their own [backdrop](../../crates/rf-app/src/dock/backdrop.rs) and [palette](../../crates/rf-app/src/dock/look.rs). The glass fits a shape inside the larger window. The tone follows the background. Keep the fallback fill when the engine cannot draw. Use the same shape for clipping and glass.

### Selection and focus

Give a selected list row a quiet fill and a short accent bar. For files and folders, `selected_item` honours `selection_accent` (palette selection at zero, accent limited to 60 percent). Keep the quiet fill for the sidebar, menus and tabs. The marker needs a relative parent. Here is the selected branch of a file row in rf-app, with GPUI's styling and parent traits in scope.

```rust
let p = crate::theme::Palette::for_window(window);
div()
    .relative()
    .bg(crate::theme::selected_item(&p, cx))
    .text_color(p.text)
    .child(crate::theme::selection_pill(&p))
    .child(name)
```

For neighbouring selected rows, use `selection_pill_joined(&p, above, below)`. The marker is 3 logical pixels wide on the physical left. Its inset changes from 8 pixels to 1 at an adjacent selection. Keep keyboard focus visible when the pointer hovers elsewhere. Hovering over another row must not erase the selected state.

## Size the parts together

Use [rf-ui tokens](../../crates/rf-ui/src/tokens.rs). `radius::SMALL`, `MEDIUM` and `LARGE` are 6, 8 and 12 logical pixels. `theme::RADIUS_SM` and `RADIUS` reuse the first two. Use `PILL` for a capsule. The Dock's **Corner roundness** (`dock_corner_radius`, 0–32, default 24) applies to islands. The desktop wallpaper has `desktop_corner_radius`, initially zero. Neither sets a global button radius.

Use `space::XS`, `SM`, `MD` and `LG` for gaps of 0.25, 0.5, 0.75 and 1 rem. Keep related items close and give groups more room. Use `typography::CAPTION`, `BODY`, `LABEL` and `TITLE` for 12, 14, 14 semibold and 20 semibold at a 16 px rem. Let the active font and text size scale them.

```rust
use rf_ui::tokens::{space, typography};

typography::BODY.apply(div()).px(space::SM).text_color(p.text).child(title)
```

Use `rf_ui::Icon` and `IconName` for interface actions. Match the nearby icon token and tint. Use the file's own icon or theme artwork for files. Give an icon-only action an accessible name and a tooltip. Avoid drawing button labels with font symbols.

Try a narrow pane before adding another column. Settings changes to an icon strip below 656 logical pixels of measured pane width. At 480, let a wide control take a line under its label. Allow descriptions to wrap. Try long translations, 125 percent text and moving between monitors with different scale factors. Convert to device pixels once at the native boundary.

## Commands and questions

Build menus with rustyfiles' own `fluent_menu`. Use `Item::action` for a command. Add `.enabled(...)`, `.checked(...)` or `.hint(...)` when appropriate. Use `.side(icon, tip, magic, run)` for one closely related action, such as the administrator variant of Open in terminal. Give the side action its own verb and use `.side_keys(...)` for its shortcut. Keep `magic` false for an ordinary button. Group several choices with `Item::sub`. Avoid a long run of nearly identical commands.

Use `menu_hover_fill()` and `menu_hover_ink()` for both mouse and keyboard highlight. Leave disabled text dim. Let the menu handle movement between panels. Its submenu delay is 220 ms and its leave delay is 300 ms. A Dock preview has separate [open, switch and close delays](../../crates/rf-app/src/dock/hover_preview.rs) with defaults of 80, 200 and 300 ms. Cancel a pending hover when its target changes. A click should work immediately.

Use [`prompt`](../../crates/rf-app/src/prompt.rs) in the owning window. A shell-thread message box can open behind it. `notice` gives information, `ask` asks yes or no and `show` can take input. For a destructive choice use `pick_rich_with_default` to put the default on Cancel explicitly. `Kind::Danger` styles a button and does not make it a safe default.

```rust
let answer = crate::prompt::ask(title, message, window, cx);
// In the async continuation, dismissal also means no.
let confirmed = answer.await.unwrap_or(false);
```

Keep focus inside the question. Check Tab, Shift+Tab, arrows, Enter, Space and Escape. On close, return focus to the caller. Never wait synchronously for an answer.

## Show what is happening

| State | Do | Avoid |
|---|---|---|
| Loading | Keep the frame usable. For slow shell commands, `Sub::Pending` can show a fallback while the items arrive. | Showing “empty” while a request is in flight |
| Empty | Distinguish an empty folder from a filter with no matches. Offer to clear the filter where possible. | Leaving an unexplained blank panel |
| Failed | Name the failed action and keep a way to retry or go back. Preserve input. | Replacing a failed read with an empty successful result |
| Ready | Apply the result to the request that still owns the view. | Letting a late result replace the next folder |

Use short verbs and the words already used for the same action. Explain the consequence of a switch in the description. Keep paths and user text separate from translated words. See [interface text](../../CONTRIBUTING.md#texts-in-the-interface).

## Try the same task several ways

- **Keyboard and speech.** Reach each action without a pointer. Check focus order, selection and dismissal with a screen reader. [Folder rows](../../crates/rf-app/src/folder_view.rs) use `.role(Role::ListBoxOption)`, `.aria_label(...)` and `.aria_description(...)`. Reserve `window.is_a11y_active()` for expensive extra description work. Check what gets announced after a change.
- **Motion.** Ask `crate::settings::animations()`. System follows Windows. With **Animations** off, go directly to the end state and stop scheduling frames. [`rf_ui::motion::fade`](../../crates/rf-ui/src/motion.rs) accepts that flag. Keep completion, focus and input independent of animation.
- **Contrast.** Check light, dark, black and a Windows high contrast theme. Look at disabled text, the focus ring, error words and selection over both bright and dark backgrounds. Test with glass unavailable too. Do not assume a dedicated high contrast palette.
- **Right to left.** Test Arabic, Hebrew or Persian and the layout override. Flow can reverse. An absolutely placed child does not mirror itself. For a trailing mark use the [bookmarks bar](../../crates/rf-app/src/bookmarks_bar.rs) pattern below. Mirror hit tests and submenu directions too. A slider measured from the physical left uses [`rtl::from_the_left`](../../crates/rf-app/src/rtl.rs). Use `rtl::display_path` only for display. Keep the original path for operations.

```rust
let mark = div().absolute();
let mark = if gpui::layout_rtl() { mark.left(px(4.)) } else { mark.right(px(4.)) };
```
