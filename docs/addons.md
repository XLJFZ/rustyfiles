# Making a rustyfiles add-on

An add-on is a program of its own that rustyfiles lists in **Settings › Add-ons**, installs with one click, starts, updates and
removes. It is never code loaded into rustyfiles: it runs as its own process, from its own folder, with the user's rights. This page
is what an add-on has to do to be listed, and how it gets into the list.

Questions are welcome in the rustyfiles [Discord](https://discord.gg/rustyfiles) (`#development`) or in an issue.

## The rules for the list

An add-on is listed, and every update of it is taken, only when all of these hold. The ones marked **look** are checked from
2026-12-24 on: by every new add-on, and by an add-on already in the list at its next update.

1. **Public source** under a licence that lets anyone read and build it (MIT, Apache-2.0, GPL and the like), in a repository of its
   own. The list's `license` field names it.
2. **Built by public CI from a tag.** The zip the list points at is made by the repository's own workflow from a `vX.Y.Z` tag and
   attached to that tag's release by `github-actions[bot]`, never uploaded by hand, so anyone can trace the file back to the source.
   [RustyGroups' release.yml](https://github.com/k1rkman/rustygroups/blob/main/.github/workflows/release.yml) is a short example.
3. **Pinned.** The list entry carries the zip's SHA-256 and size. rustyfiles refuses a download that differs.
4. **No surprises.** It does not update itself past the pinned version (rustyfiles updates it), does not add itself to the start
   with Windows unless the user turns that on, asks for administrator rights only when the user does something that needs them,
   and sends nothing over the network beyond what its description says.
5. **Undoes itself.** If it changes anything outside its own folder and its settings (a Run entry, a scheduled task, the cursors,
   hidden files), it takes an argument that puts it all back, named in the entry's `uninstall`. rustyfiles runs it just before Remove.
6. **look: follows rustyfiles' look.** It reads [`look.json`](#the-look-lookjson) when it starts and follows it while it runs:
   - the theme (light, dark or black) and the colours of the file,
   - the accent colour,
   - the interface font and the text size,
   - the language, where the add-on has that language (English is the fallback),
   - the window material: Mica, Mica Alt, Acrylic, Solid, or HyperGlass (`glass`, see [HyperGlass](#hyperglass)). An add-on
     without windows of its own (a tray helper, a command) has nothing to follow here.

   An add-on may have its own settings that override these (its own accent, say), but out of the box it looks like rustyfiles.
7. **Tried.** The pull request says what was tried and on which Windows, and what was not tried. A picture of a window helps.

We read the source at the tagged version (the parts that touch the disk, the registry, other processes and the network), check the
CI-built zip and its SHA-256, and have VirusTotal scan it before an entry or an update goes in. A new community add-on is listed as
experimental.

## The package

- One zip per processor: `x64`, and `arm64` if you can build it (a GitHub runner cross-compiles it).
- The program is at the top of the zip and named after the add-on's id: `<id>.exe`. Anything else it needs sits beside it.
- rustyfiles unpacks it into `<add-ons folder>\<id>\<version>\` and keeps `installed.json` (version, program) in `<add-ons folder>\<id>\`.
  The add-ons folder is `%LOCALAPPDATA%\rustyfiles-addons` for an installed rustyfiles, and the `addons` folder of the data folder for
  a portable copy or a copy started with `RUSTYFILES_CONFIG_DIR`.
- rustyfiles puts a shortcut called by the entry's `name` in the Start menu (the user can turn that off), so the name has to be one a
  file can have. Your add-on is then found in Start and in HyperSearch; do not make a shortcut of your own there.
- Keep your settings and data outside that folder (in `%APPDATA%\<your add-on>`, say): an update puts a new version folder there and
  removes the old one.

## How rustyfiles starts it

**Open** starts the program with `--theme <system|light|dark|black> --lang <code>` (rustyfiles' language setting: `system`, or a
language code such as `en`, `tr`, `de`) and the environment variable `RUSTYFILES_LOOK` set to the full path of `look.json`. Some add-ons get one
more argument from their own card (hypersnip: `--snip`, `--settings`). Accept unknown arguments quietly: a later rustyfiles may
pass more.

A program can be started without these too (from its own shortcut, or by Windows at sign-in). Then find `look.json` two folders
above the program's folder (`<add-ons folder>\look.json`), and use the system's theme when there is none.

Before **Remove**, rustyfiles runs the program once with the entry's `uninstall` argument and waits for it (up to two minutes, so a
UAC prompt can be answered), then ends whatever still runs from its folder and deletes the folder.

## The look: `look.json`

rustyfiles writes it whenever its look changes: the theme or the theme folder, the accent (also Windows' accent when rustyfiles
follows it), the font or text size, the material or HyperGlass' values, the language. It is written whole and then moved into place,
so a reader never sees half of it. The example below shows the layout; the values are whatever the user chose. Watch the file (`ReadDirectoryChangesW` on its folder, or its modified time now and then) and
apply a new one while running.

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
  "glass": { "frost": 50, "tint": 50, "refraction": 50, "saturation": 50, "surface": 50 },
  "colors": {
    "window": "#20202066",
    "sidebar": "#00000000",
    "content": "#14141473",
    "card": "#2C2C2C",
    "text": "#FFFFFFF0",
    "text_secondary": "#FFFFFFB3",
    "text_tertiary": "#FFFFFF75",
    "border": "#FFFFFF14",
    "divider": "#FFFFFF12",
    "accent": "#29F7FF",
    "accent_text": "#000000E6",
    "hover": "#FFFFFF0F",
    "pressed": "#FFFFFF1A",
    "selection": "#FFFFFF16",
    "danger": "#FF99A4"
  }
}
```

| Field | What it is |
|---|---|
| `version` | The file's layout. A new field does not raise it; a changed meaning does. Read what you know, ignore the rest. |
| `theme` | What is on screen now: `light`, `dark` or `black` (opaque black, no material). |
| `theme_setting` | What the user chose: `system`, `light`, `dark` or `black`. |
| `language` | The language rustyfiles' interface is in now (`en`, `tr`, `de`...), never `system`. |
| `accent` | The accent colour in use (the user's, the theme folder's or Windows'). |
| `font` | The interface font's family. |
| `text_percent` | The text size, percent of the usual (87, 93, 100, 112 or 125). |
| `material` | The window material in use: `mica`, `mica_alt`, `acrylic`, `solid` or `glass`. It is the one rustyfiles really draws: without a graphics card that can draw HyperGlass it is `acrylic`, and where Windows has no materials (Windows 10) `solid`. |
| `glass` | With `glass`: HyperGlass' five values, 0 to 100. `null` otherwise. |
| `colors` | The palette rustyfiles draws with, the theme folder's colours included. `#RRGGBB`, or `#RRGGBBAA` for a colour meant to lie over the material. |

## HyperGlass

When `material` is `glass`, draw your windows with HyperGlass, rustyfiles' glass: the crate
[`rf-glass`](../crates/rf-glass) is made to be used alone (HyperTask and RustyWallpaper do), as a git dependency on a rustyfiles
commit:

```toml
rf-glass = { git = "https://github.com/gelenmedya/rustyfiles", rev = "<a commit of main>" }
```

`rf_glass::attach(hwnd, dark)` puts the glass behind a window and `rf_glass::set_look(LookParams { .. })` sets the four look
values (`frost`, `tint`, `refraction`, `saturation`) for all of them; `surface` is the strength of your own wash over the glass, as rustyfiles' windows lay `colors.window` and `colors.content` over it. When the glass cannot start
(no graphics card for it, an old Windows), fall back to Acrylic, as rustyfiles does.

## The list entry

The list is [`addons.json`](../addons.json) at the top of this repository. Add one entry at its end and change nothing else:

```json
{
  "id": "myaddon",
  "name": "MyAddon",
  "version": "0.1.0",
  "license": "MIT",
  "by": "community",
  "author": "your-github-name",
  "experimental": true,
  "source": "https://github.com/you/myaddon",
  "files": {
    "x64": { "url": "https://github.com/you/myaddon/releases/download/v0.1.0/myaddon-0.1.0-x64.zip", "sha256": "<64 hex digits>", "size": 1234567 },
    "arm64": { "url": "https://github.com/you/myaddon/releases/download/v0.1.0/myaddon-0.1.0-arm64.zip", "sha256": "<64 hex digits>", "size": 1234567 }
  },
  "uninstall": "--uninstall",
  "icon": "https://github.com/you/myaddon/releases/download/v0.1.0/myaddon-256.png",
  "summary": "One line: what it is",
  "description": "What it does, at length. Say what it sends over the network, if anything.",
  "usage": "How it is used once installed, and where its settings are.",
  "screenshots": ["https://raw.githubusercontent.com/you/myaddon/v0.1.0/assets/screenshot.png"]
}
```

- `version` is a plain version (digits and dots). An update is a newer `version` with new files.
- `uninstall` is one argument starting with `--`, never a command line.
- `icon` and `screenshots` are `https` addresses of PNG, JPEG or WebP pictures (an icon may also be ICO or SVG).
- `summary`, `description` and `usage` are in English; rustyfiles shows them as they are unless an optional `locales` map provides translations keyed by language code (e.g. `"zh-Hans"`), with missing fields falling back to English.

Before you open the pull request, run the list's tests: `cargo test -p rf-app --lib addons_page`. To try your entry in rustyfiles
before it is listed, point a test copy at your own list: `RUSTYFILES_ADDONS_MANIFEST=<path to your addons.json>`, together with
`RUSTYFILES_CONFIG_DIR=<an empty folder>` and `RUSTYFILES_MULTI_INSTANCE=1` so your own settings are not touched.

## The pull request

- Title in the list's style: "MyAddon joins the add-on list" for a new one, "MyAddon in the add-on list is 0.2.0" for an update.
- Say what it is, link the CI run that built the zip, what changes outside its own folder and how `uninstall` undoes it, what it
  sends over the network, and how it follows `look.json`.
- Say what you tried (Windows version, Install, Open, Remove from rustyfiles' window) and what you did not.
