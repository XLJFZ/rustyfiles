# Argus Mono

A monochrome theme bundle for rustyfiles: near-black graphite surfaces, soft white line work, a matching icon family and a quiet procedural background. Everything here is original and MIT licensed.

The Add-ons → Themes store entry installs `argus-mono.zip`, which contains:

| Path in the ZIP | Contents |
| --- | --- |
| `theme.toml` | 21-colour `[dark]` palette (the primary design) and its 21-colour paper-grey `[light]` counterpart, plus the `[appearance]` settings for the window background and Solid material |
| `icons/` | 90 PNG icons (256×256): `folder`, `file` and 88 file extensions, with an original block-stencil alphabet for labels. `exe` and `lnk` are intentionally absent: rustyfiles puts a theme picture for an extension ahead of a program's or shortcut's own icon, so those two would turn every shortcut and executable into one generic sheet |
| `background.png` | the Monolith wallpaper (1920×1080), shown behind the window at 15% opacity by `[appearance]`; the Windows wallpaper itself is not changed |
| `preview.png` | a desktop mockup for the theme preview |
| `LICENSE` | MIT licence |

Other Argus Mono wallpapers, generic application icons and the Python generators are not part of the store bundle; the store carries no code.

## Palette

| | Dark | Light |
| --- | --- | --- |
| Window | `#090909` | `#F2F2F2` |
| Card | `#181818` | `#FFFFFF` |
| Text | `#F4F4F4` | `#0E0E0E` |
| Secondary text | `#C2C2C2` | `#3C3C3C` |
| Accent | `#E4E4E4` | `#1C1C1C` |
| Accent text | `#101010` | `#F7F7F7` |

The dark side is meant for Solid background material, where the palette shows as written. The bundle's `[appearance]` table sets `backdrop = "solid"` and a 15% Monolith window background.
