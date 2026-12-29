# The add-on catalogue

Return to [Making an add-on](../addons.md) for packaging, testing and review.

[addons.json](../../addons.json) contains one object with an `addons` array. Append one object to that array. The [parser](../../crates/rf-app/src/addons.rs) calls these types `Manifest`, `AddonInfo`, `AddonLocaleText` and `FileRef`. The online add-on list has a 1 MiB read limit.

This is a template for a community entry. Replace the example addresses, author, licence, size and digest with the actual release details. For local testing use the [working example](../addons.md#try-a-small-command).

```json
{
  "id": "lookcopy",
  "name": "Look copy",
  "version": "0.1.0",
  "license": "MIT",
  "source": "https://github.com/OWNER/lookcopy",
  "by": "community",
  "author": "AUTHOR",
  "experimental": true,
  "files": {
    "x64": {
      "url": "https://github.com/OWNER/lookcopy/releases/download/v0.1.0/lookcopy-0.1.0-x64.zip",
      "sha256": "REPLACE_WITH_64_HEX_DIGITS",
      "size": 123456
    }
  },
  "icon": "https://github.com/OWNER/lookcopy/releases/download/v0.1.0/icon.png",
  "summary": "Save a copy of the current appearance.",
  "description": "Saves one local snapshot of look.json. No network requests.",
  "usage": "Press Open to replace snapshot.json under the lookcopy folder in your application data. There are no settings.",
  "locales": {
    "tr": { "summary": "Geçerli görünümün bir kopyasını kaydedin." }
  },
  "screenshots": []
}
```

## Fields

The first five strings must be present to parse an entry. A field that can be omitted when reading an old list may still be required for a new listing.

| Field | Meaning and checks |
|---|---|
| `id` | Stable folder and program stem. Use a unique nonempty string of ASCII letters, digits, hyphens or underscores. The ZIP must contain `<id>.exe` at its root. |
| `name` | Display and shortcut name. Choose a valid Windows file name with no surrounding spaces or trailing dot. The list test checks names of openable programs for duplicates ignoring case. |
| `version` | Use digits and dots, such as `0.1.0`, without the tag's `v`. See ordering below. |
| `license` | Licence of the public source, for example `MIT`. |
| `source` | Public repository URL. A recognised GitHub repository also supplies star and download counts. |
| `files` | Map from processor keys to file objects. Defaults to empty. A missing build cannot be installed on that processor. |
| `extension` | Optional single file object for a separate browser-extension ZIP. See below. |
| `by` | Set `community` for an outside project. The parser recognises it after trimming and ignoring case. Missing or other values count as rustyfiles. The list test requires an explicit maker. Use no surrounding spaces. |
| `author` | Display name beside the community badge. Optional to parse. The list test requires it for a community project. Give the public project or author name. |
| `experimental` | Boolean, defaults to false in the parser. Use true for a new community listing. |
| `icon` | Optional to parse. The [catalogue tests](../../crates/rf-app/src/addons_page.rs) require an `https://` logo for every entry. Use PNG, ICO or SVG, at most 2 MiB. Use a URL ending in `.svg` for SVG. |
| `summary` | Optional English line for the store row. Say what the user can do. |
| `description` | Optional English details in the expanded row. Include network use and changes outside the program folder. |
| `usage` | Optional English instructions. Include how to start it, where settings live and how to undo changes. |
| `locales` | Optional object mapping language codes to translated `summary`, `description` and/or `usage` strings. Defaults to empty. |
| `screenshots` | Optional array of HTTPS picture URLs. Use PNG, JPEG or WebP. The reader allows 8 MiB per download and 8192 pixels per side. Pictures are cached by URL. Give changed pictures new URLs. |
| `uninstall` | Optional single argument starting with `--` and containing no whitespace, such as `--uninstall`. Required when [cleanup](../addons.md#updates-and-removal) is needed. A whole command line is ignored. |

## Files and versions

Windows looks up `files.x64` or `files.arm64` for the running build. Supply x64 and include ARM64 if available. There is no cross-architecture fallback in `AddonInfo::file`. Keys beginning with `macos` or `linux` contribute platform labels on the card. See the macOS keys on inalterm. Labels alone do not install another platform's package.

Each file object has two required strings, `url` for the actual ZIP and `sha256` for its SHA-256 in hexadecimal. `size` is an unsigned 64-bit byte count. It defaults to zero (unknown). Supply the real count for review. The downloader uses it for progress and to notice a short HTTP response. The download cap is 2 GiB. The digest comparison decides whether the downloaded bytes match. Compute both on the finished CI asset, before extraction.

```powershell
$asset = Get-Item -LiteralPath .\lookcopy-0.1.0-x64.zip
$asset.Length
(Get-FileHash -LiteralPath $asset.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
```

`valid_version` allows up to 64 ASCII letters, digits, dots, hyphens and underscores with no empty dot components. `newer` strips leading lowercase `v` characters, splits on dots or hyphens and compares the first three parts numerically. An unparseable part becomes zero. Thus `0.10.0` follows `0.9.0`, but changing only a fourth part will not signal an update. Use three numeric parts.

The optional `extension` uses the same file object. It must contain `manifest.json` at the ZIP root. The browser loads the extracted folder by hand. An already prepared extension can be updated in place. The current extension card describes hyperdownload. A browser extension is separate from the add-on executable.

## Translated text

Use the exact codes offered by [`Lang::all`](../../crates/rf-i18n/src/lib.rs), such as `tr`, `de-DE` or `zh-Hans`. Tests require a known code, at least one field per locale and nonblank text in every supplied field. Keep the English fields at the top.

The reader tries a case-insensitive exact tag first. For Chinese it then selects `zh-Hant` for traditional variants or `zh-Hans` otherwise. For other languages it tries the primary code and then a matching language family. Within the chosen entry each missing field falls back independently to English. In the example, Turkish readers get the Turkish summary and the English details.
