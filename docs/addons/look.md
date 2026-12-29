# Following look.json

[Making an add-on](../addons.md) explains when your program starts. Use the [appearance file](../../crates/rf-app/src/addon_look.rs) for windows. Leave rustyfiles' private settings file alone.

## Find and follow the file

1. Read the path in `RUSTYFILES_LOOK`. For a direct start, go up two directories from the executable's directory. From `<root>/<id>/<version>/<id>.exe` that gives `<root>/look.json`. Resolve assets relative to the executable, never the caller's working directory.
2. Read a snapshot before drawing if available. The main process writes in the background. The file can arrive after launch. With no usable snapshot, use the launch preferences or system appearance and a readable fallback font.
3. Watch the containing directory for replacement of `look.json`, or check its modification time occasionally. The writer creates `look.json.tmp` and renames it. Reopen by name after a change. Parse off the window thread, keep the last good snapshot on failure and apply a complete change together.
4. Reapply colours and materials to open windows. Remeasure text after font, scale or language changes. Drop the watch when the last consumer goes away.

The main process refreshes the snapshot on settings and appearance updates and before launching an add-on. [Settings](../../crates/rf-app/src/settings.rs) calls `addon_look::refresh`. Side processes and one-shot runs skip writing. Identical serialised contents are skipped. Expect changes to theme, theme folder, accent, font, text size, material, glass values or language. Never rely on an event for every click.

## Version 1

These values illustrate the shape. Use the actual file for colours.

```json
{
  "version": 1,
  "theme": "dark",
  "theme_setting": "system",
  "language": "en",
  "accent": "#29F7FF",
  "font": "Segoe UI Variable Text",
  "text_percent": 100,
  "material": "glass",
  "glass": {
    "frost": 52, "tint": 50, "refraction": 67, "saturation": 62, "surface": 50
  },
  "colors": {
    "window": "#20202066", "sidebar": "#00000000",
    "content": "#14141473", "card": "#2C2C2C",
    "text": "#FFFFFFF0", "text_secondary": "#FFFFFFB3",
    "text_tertiary": "#FFFFFF75", "border": "#FFFFFF14",
    "divider": "#FFFFFF12", "accent": "#29F7FF",
    "accent_text": "#000000E6", "hover": "#FFFFFF0F",
    "pressed": "#FFFFFF1A", "selection": "#FFFFFF16", "danger": "#FF99A4"
  }
}
```

| Key | How to use it |
|---|---|
| `version` | Layout version. Added fields can appear without a version change. Ignore unknown keys. A changed meaning needs a new version. |
| `theme` | Resolved `light`, `dark` or `black`. Black uses an opaque black base and `solid`. |
| `theme_setting` | Preference including `system`. Use `theme` for the current drawing. |
| `language` | Resolved interface code. Follow it when supported, otherwise use English. The launch argument can still say `system`. |
| `accent` | Resolved accent, also in `colors.accent`. Use it for the primary action and selection marker. |
| `font` | Interface family name. Fall back if empty or unavailable. A font loaded privately in rustyfiles may be unavailable in your process. |
| `text_percent` | Stored size percentage. Multiply the base text size by this value divided by 100. The picker offers 87, 93, 100, 112 and 125. A theme folder's own size can override the host's drawing without changing this exported field. |
| `material` | `mica`, `mica_alt`, `acrylic`, `solid` or `glass`. Follow the value supplied. System materials and GPU glass have different availability checks. |
| `glass` | Object only for `glass`, otherwise `null`. See the five controls below. |
| `colors` | Resolved palette including theme-folder colours. Decode `#RRGGBB` as opaque and `#RRGGBBAA` with alpha last. |

Use `window` over the material, `sidebar` for navigation, `content` for the work area and `card` for grouped controls. Keep alpha when compositing. Use `text` for primary labels, `text_secondary` for explanations and `text_tertiary` for dimmed text. `border` outlines a control and `divider` separates groups.

Use `accent_text` on `accent`. Use `hover` and `pressed` for interaction, `selection` for the quiet selected fill and `danger` for a destructive action with a clear label. Keep keyboard focus visible.

**Corner roundness is absent from version 1.** Use system corners for normal windows. For controls follow the [shared radii](../contributing/design.md#size-the-parts-together). For custom shapes match the clipping and glass radii yourself. Dock island and desktop wallpaper settings cannot be inferred from this file.

## HyperGlass

Use [rf-glass](../../crates/rf-glass/src/lib.rs) on Windows. It can be a standalone Git dependency pinned to a rustyfiles commit. Use the same four 0–100 values, as floats, in `rf_glass::LookParams`. `frost` controls blur, `tint` applies the theme tone, `refraction` bends the edges and `saturation` changes colour strength. `set_look` affects every attached window in your process.

```rust
fn start_glass(hwnd: isize, dark: bool, params: rf_glass::LookParams) -> bool {
    rf_glass::set_look(params);
    rf_glass::attach(hwnd, dark)
}
```

Keep a readable fill until `rf_glass::state(hwnd)` reports `GlassState::Running`. If attachment fails or glass stops, fall back to Acrylic where available or a solid surface. `set_dark` updates the tint for a theme change. Call `detach` when leaving glass or destroying the window. The capture mode can affect whether the window appears in screenshots. Check the result before attaching a picture.

The fifth value, `surface`, controls **your own** window and content opacity. Follow [`glass_washes`](../../crates/rf-app/src/theme.rs). Replace the two alpha values and make the sidebar clear while glass is showing. Interpolate linearly between adjacent points.

| Surface | Dark window / content | Light window / content |
|---|---|---|
| 0 | 0 / 0 | 0 / 0 |
| 50 | 0.18 / 0.22 | 0.20 / 0.35 |
| 100 | 0.40 / 0.45 | 0.30 / 0.50 |

Try a running window while changing theme, accent, language and scale. Switch from glass to solid and back. Try a direct start with no file and a later replacement. Check for duplicate watchers and retained textures in the [leak check](../contributing/performance-and-memory.md#required-leak-check).
