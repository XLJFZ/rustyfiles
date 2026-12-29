# Making a rustyfiles add-on

An add-on is a separate program. **Settings › Add-ons › Add-on store** lists it, downloads a pinned package, starts it and manages updates and removal. It runs with the user's rights. The catalogue gives it no access to rustyfiles' internal views or Settings controls.

Use an add-on for a command, window or tray helper that can work independently. For colours, fonts and file icons alone, make a [theme folder](themes.md). For a command inside the file manager itself, discuss a [change to rustyfiles](../CONTRIBUTING.md). Questions are welcome in an issue or the development channel on [Discord](https://discord.gg/rustyfiles).

## The rules for the list

- Publish the source in its own repository with a licence that lets people read and build it. Name the licence in the entry.
- Build from a `vX.Y.Z` tag in public CI. Have the repository's workflow attach the ZIP to that tag's release as `github-actions[bot]`. Use the exact released ZIP for the byte count and SHA-256. A hand-uploaded archive breaks that chain. See [an example release workflow](https://github.com/k1rkman/rustygroups/blob/main/.github/workflows/release.yml).
- Leave updates to rustyfiles. Do not replace the pinned binary yourself. Start at sign-in only when the user asks. Ask for administrator rights only for a user action that requires them.
- State what leaves the machine, where it goes and what triggers it. Include background connections and downloads. Send only what you describe. If everything stays local, say so. Explain where settings and data remain after removal.
- Undo changes outside your folder and settings with an [uninstall argument](#updates-and-removal).
- Follow the [live appearance file](addons/look.md) by default. Users can override the appearance in your settings. Since 24 December 2026 this rule applies to new listings and to existing entries at their next update. A windowless command has no window to style.
- Tell reviewers what you tested on Windows and what you could not test. A new community entry starts as experimental.

## Try a small command

This Windows example saves a copy of the current `look.json` for a theme author. Each press of **Open** takes one snapshot and exits. It needs no server, sign-in entry, custom window or running helper. It writes only its own data and ignores extra arguments.

In a separate, empty scratch folder, save this as `lookcopy.rs`. It uses only the Rust standard library.

```rust
#![windows_subsystem = "windows"]

use std::{env, fs, io, path::PathBuf, thread, time::Duration};

fn main() -> io::Result<()> {
    if env::args_os().skip(1).any(|arg| arg == "--uninstall") {
        return Ok(());
    }
    let exe = env::current_exe()?;
    let root = exe.ancestors().nth(3);
    let source = env::var_os("RUSTYFILES_LOOK").map(PathBuf::from)
        .or_else(|| root.map(|p| p.join("look.json")))
        .ok_or_else(|| io::Error::other("No look file path"))?;
    let data = env::var_os("RUSTYFILES_CONFIG_DIR")
        .or_else(|| env::var_os("APPDATA"))
        .ok_or_else(|| io::Error::other("No data folder"))?;
    let folder = PathBuf::from(data).join("lookcopy");
    fs::create_dir_all(&folder)?;
    for _ in 0..10 {
        if let Ok(bytes) = fs::read(&source) {
            return fs::write(folder.join("snapshot.json"), bytes);
        }
        thread::sleep(Duration::from_millis(100));
    }
    Err(io::Error::other("Could not read look.json"))
}
```

Use an x64 Rust toolchain for this x64 example. Run these PowerShell lines in the scratch folder. This **local test list** uses an absolute package path. It has no public logo or release and is unsuitable for submission.

```powershell
rustc --edition 2024 -O .\lookcopy.rs -o .\lookcopy.exe
if ($LASTEXITCODE -ne 0) { throw 'Build failed' }
Compress-Archive -LiteralPath .\lookcopy.exe -DestinationPath .\lookcopy.zip -Force
$zip = Get-Item -LiteralPath .\lookcopy.zip
$package = @{
    url = $zip.FullName
    sha256 = (Get-FileHash -LiteralPath $zip.FullName -Algorithm SHA256).Hash
    size = $zip.Length
}
$entry = @{
    id = 'lookcopy'
    name = 'Look copy'
    version = '0.1.0'
    license = 'MIT'
    source = ''
    by = 'community'
    author = 'Look copy project'
    experimental = $true
    files = @{ x64 = $package }
    summary = 'Save the current appearance to a local file.'
}
$list = @{ addons = @($entry) } | ConvertTo-Json -Depth 6
$manifest = Join-Path $zip.DirectoryName 'local-addons.json'
[IO.File]::WriteAllText($manifest, $list, [Text.UTF8Encoding]::new($false))
$env:RUSTYFILES_ADDONS_MANIFEST = $manifest
```

In the same session, go to the rustyfiles repository root. Follow [Start a test copy](contributing/testing.md#start-a-test-copy) from the `$tag` line and use `--settings=addons` in place of `"$files"`. Keep the manifest variable set. The store can still request other catalogue data.

Choose **Install** and **Open**. Compare `lookcopy\snapshot.json` with `addons\look.json` under the test configuration. Change the theme, wait for the file to change, open again and compare. Remove the add-on. Its installation folder should be gone. The saved snapshot remains. Before publishing a command like this, make its destination and any failure visible to the user.

## Package and describe it

Build a ZIP per processor. Put `<id>.exe` at its **top level**. Put supporting files beside it. A ZIP containing `lookcopy\lookcopy.exe` will fail. The special rclone layouts for hyperdrive apply to that built-in integration only.

```text
lookcopy-0.1.0-x64.zip
  lookcopy.exe
```

Follow the [catalogue field reference](addons/catalogue.md) to turn the local entry into a public one. It covers every field, translated text, pictures, browser extensions and version ordering.

rustyfiles extracts the program into `<root>\<id>\<version>\`. It records the version, executable and name in `<root>\<id>\installed.json`. Installed copies normally use `%LOCALAPPDATA%\rustyfiles-addons`. Portable copies and copies with `RUSTYFILES_CONFIG_DIR` use `addons` under their data folder.

Keep settings and user files outside the version and installation directories. An installed copy can maintain a Start menu shortcut under the entry's `name`. The user can switch this off. Portable and test copies skip that synchronisation. Avoid a second shortcut of your own.

## Start and run

**Open** supplies `--theme` with `system`, `light`, `dark` or `black`, and `--lang` with the language preference, which can be `system`. `RUSTYFILES_LOOK` points to the appearance file when available. Some integrated cards pass extra arguments, such as `--snip` or `--settings` for hypersnip. Ignore unknown arguments and support a direct shortcut launch with none.

Read the [appearance guide](addons/look.md) before drawing a window. A command can exit as soon as it finishes. For a resident tool, handle repeated launches yourself. The [launcher](../crates/rf-app/src/addons_page.rs) starts the executable again. A typical single-instance design uses a per-user lock and a local channel. Forward the request to the existing process, show the requested window and let the second process exit. Handle cleanup before the “already running” exit. Keep test and normal instances separate.

Give users a way to reach your settings and tell them where it is in `usage`. The built-in Settings buttons are selected by `has_settings` in the app. There is no catalogue key that creates a page.

At rest, stop drawing hidden windows and suspend unused timers. Reuse a watcher across windows where appropriate. Release subscriptions, threads, handles and textures with their owner. For a resident program run the [required leak check](contributing/performance-and-memory.md#required-leak-check) on its own PID, including repeated Open, close and return to the tray. Check idle CPU and GPU use after rest.

## Updates and removal

For an update, publish a new tag and raise the entry's version. Replace each changed URL, byte count and hash together. Test an upgrade from the previous listed build. Check that settings survive, old processes let go of files and the next launch runs the new code.

With an installed add-on, rustyfiles checks after about 30 seconds and then every six hours. **Update add-ons automatically** starts off. The [installer](../crates/rf-app/src/addons.rs) verifies the hash, stages the archive and checks the program before switching `installed.json`. It tries to remove earlier versions. Locked files can remain. Update is not an uninstall callback.

If you change anything outside your installation and settings, provide one argument such as `"--uninstall"`. **Remove** starts the installed program with that argument alone when available. It waits up to 120 seconds, then proceeds with stopping remaining programs in that directory and removing the installation. Do not depend on a nonzero exit code cancelling removal.

1. Recognise the argument before opening a window or activating another instance. Tell a running copy to save and stop.
2. Remove your own sign-in entries, scheduled tasks, hooks and integrations. Restore cursor changes or files you hid. Keep the previous state so you can undo only your own changes.
3. Stop helpers, release files and exit promptly. Make a second cleanup harmless. Leave user documents alone. Document retained settings or exports. If you made no changes needing cleanup, omit `uninstall`.

## Submit and review

For a new listing append one entry to [addons.json](../addons.json). For an update touch only your entry. Use a title like “Look copy joins the add-on list” or “Look copy in the add-on list is 0.2.0”.

- [ ] Link the source tag, public CI run, release and licence. Check the downloaded assets against the entry for each processor.
- [ ] Run `.\scripts\cargo-guard.cmd test -p rf-app --lib addons` from the repository root with your proposed entry in the repository list. This matches both `addons` and `addons_page` tests. They check maker, author, shortcut names, logos and translations in the repository list even when you use a local manifest.
- [ ] Try Install, Open twice, direct launch, a live look change, update and Remove with the program running. Check removal again after a clean install. Give the Windows version, measurements, pictures for visible changes and anything untested.
- [ ] State network use, external changes, what cleanup restores and what stays. Describe your appearance handling and fallback.

Reviewers read the **tagged source**, especially disk, registry, process and network code. They check the public CI package and SHA-256 and have VirusTotal scan it. Updates go through the same review. A hand-uploaded ZIP, a wrapper folder, a hash from a different build, a missing HTTPS logo, undeclared network use, incomplete cleanup or a window that ignores appearance changes are reasons to send an entry back.
