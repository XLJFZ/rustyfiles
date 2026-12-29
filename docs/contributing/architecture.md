# Where a change belongs

Follow the work from the click to the result. For example, opening a menu needs a window now, shell items later and a way to discard the answer if the user has moved on. Keep those three decisions separate.

## Find the owner

The [workspace manifest](../../Cargo.toml) lists the members and pins the project's GPUI fork. Crate paths below are under `crates/`.

| Area | Code |
|---|---|
| Windows and Linux interface | `rf-app` holds the windows, commands, Settings pages, DirectLook and Windows shell host. `rf-ui` supplies GPUI controls, input, icons and tokens. |
| Platform services | `rf-win` handles Windows APIs, shell integration and file operations. `rf-linux` supplies the Linux side. `rf-startup` holds the portable sign-in planner. |
| Shared data and operations | `rf-core` holds entries, locations, navigation and sorting. `rf-archive` reads and writes archives. `rf-nearby` implements [Ferry](../nearby-protocol.md). `rf-convert` chooses conversion targets and writes output. |
| Preferences and words | `rf-settings` owns values, defaults, migration and storage. `rf-i18n` resolves translations. English pairs and locale files live in `rf-app`. |
| Drawing and media | `rf-glass` draws HyperGlass. `rf-player` handles playback, `rustdecoder` decodes media and `rf-jxl` encodes thumbnail images. `tools/gpustress` is a separate renderer load tool. |
| Process boundaries | `rf-launcher` builds the launch helpers. `rf-dialog` is the Open/Save DLL. `rf-shellguard` watches the shell. `rf-elevate` supplies the elevated helper. |

## One executable can have several jobs

[rf-app's entry point](../../crates/rf-app/src/lib.rs) dispatches by argument. A second file-manager launch normally passes a request to the existing instance. Closing the last window can leave that process running. A window's lifetime can therefore be much shorter than a cache's or a subscription's.

- DirectLook runs as `rustyfiles.exe --directlook`. [directlook.exe](../../crates/rf-launcher/src/directlook.rs) starts that mode for callers that use the old name. DirectLook has [its own instance channel](../../crates/rf-app/src/look/ipc.rs).
- `--dock` and `--shell` enter the Dock host in its own process. The [host](../../crates/rf-app/src/dock/host.rs) manages monitor windows. [parts.rs](../../crates/rf-app/src/dock/parts.rs) decides which parts run. `dock_enabled` starts off. Desktop, taskbar hiding, Windows key, switcher, tray and volume keys have individual choices. `desktop_only` allows the desktop alone. Shell mode has extra safeguards. Use `parts::runs` instead of inferring behaviour from one stored field.
- The [guard](../../crates/rf-shellguard/src/lib.rs) keeps crash recovery and the return to Explorer separate from the host. Its state machine can be tested with fakes. The [sign-in runner](../../crates/rf-app/src/shell/startup.rs) requires the guard's signal, a check for Explorer and a session marker. See [startup](../shell-startup.md).
- [rf-dialog](../../crates/rf-dialog/src/lib.rs) runs inside another program. It forwards setup to the real Windows dialog. If the caller adds custom controls or rustyfiles cannot answer, Windows can show the prepared dialog. Preserve that fallback.
- [Add-ons](../addons.md) are separate programs. A failed download, missing executable or unavailable service should affect its own action. Let the rest of the window work.

## Keep the window responsive

1. **On the GPUI thread**, handle input and paint from state already in memory. Copy the request data and publish a loading state. Never wait here for disk access, directory walks, registry or shell queries, network requests, child processes, thread joins or a lock held across slow work. An `async` block still blocks its executor until it yields.
2. **On a worker**, do the blocking work. For a small example, follow `extension_info_on_page` in [addons_page.rs](../../crates/rf-app/src/addons_page.rs). It tracks in-flight requests, calls `cx.background_spawn` and caches the result. Avoid queuing another read on every frame.
3. **Back on the interface thread**, check that the owner and request still match. A result for the previous folder cannot replace the current list. Discard obsolete work, invalidate only the affected state and show a local error or fallback. Keep cleanup working after cancellation and failure.

### The shell STA

Some Windows shell objects need a single-threaded COM apartment with a message loop. A general worker that never pumps messages can leave a handler waiting forever. [sta.rs](../../crates/rf-win/src/sta.rs) owns long-lived shell threads and hidden owner windows.

Use `sta::run` for posted work. From a worker, `sta::call(limit, f)` can return a value or `None` on timeout. A timeout bounds the caller's wait. A job already running may finish later. Keep COM objects on their owning thread and pass ordinary data back. Never hold an interface lock while waiting.

Follow the existing dedicated routes for menus (`run_menu`), drag (`run_drag`), previews (`run_preview`), clipboard (`run_clipboard`) and launches (`call_launch`). A slow preview must not queue every launch behind it. A separate thread still shares process memory. Release builds abort on panic. Return an error for bad input and test the failure path. For a real example of a shared time budget, see [jump lists](../jumplists.md).

## Follow a setting from disk to search

Search for `tab_terminal_button` to follow a small existing switch. Its current default is on. Give a **new** option a switch of its own and default it off unless it fixes a problem.

1. In [rf-settings](../../crates/rf-settings/src/lib.rs), add the field and default. Check older files with the field missing, invalid values and a save and reload. Keep migration with the stored values.
2. In [settings_spec.rs](../../crates/rf-app/src/settings_spec.rs), give the field exactly one entry in `PLACEMENT`. The example is `p("tab_terminal_button", Some(Tabs), Top)`. Use `Hero` for a page's main control, `Child` for a subordinate option, `State` for stored page state and `Bookkeeping` with no page for internal tracking. [Page reset](../../crates/rf-app/src/settings_reset.rs) reads this mapping.
3. Match the row's Turkish title and display type in `LABELS` where applicable. The example is `("tab_terminal_button", "Sekmelerde terminal düğmesi", Shown::Switch)`. Add the English pair in [i18n_en.rs](../../crates/rf-app/src/i18n_en.rs). For a new page, check the category, address and mapping in [settings_nav.rs](../../crates/rf-app/src/settings_nav.rs).
4. Build the card in [settings_view.rs](../../crates/rf-app/src/settings_view.rs). The control is `sw("tab-terminal", p, s.tab_terminal_button, |s, v| s.tab_terminal_button = v)`. Keep its element ID stable. For the Dock, follow [`dock_page::entries`](../../crates/rf-app/src/dock_page.rs) for section, prerequisites, title and control. Keep disabled choices understandable.
5. Apply behaviour in rf-app. [`settings::update`](../../crates/rf-app/src/settings.rs) changes the global, applies effects, schedules a background save and refreshes windows. DirectLook reload and Dock synchronisation depend on the saved file. Use `update_live` for a continuous drag. The example's consumer is [workspace.rs](../../crates/rf-app/src/workspace.rs).
6. Search collects text by building the pages. Standard cards record their title and description. A custom row must participate too. While `collecting()` is true, include searchable children and skip probes, downloads and other side effects. [settings_search.rs](../../crates/rf-app/src/settings_search.rs) matches and ranks the words. Try the translated title, English, a disabled parent, the copied link, page reset and reopening the window.

Run the [Settings tests](testing.md#choose-the-smallest-test). They catch missing placements, mismatched labels, untranslated sources and links that miss the row.

## Check other platforms

- **Mac.** The AppKit app in `macos/` and its [UniFFI bridge](../../crates/rf-mac/Cargo.toml) build separately on a Mac. Search `crates/rf-mac` for uses of any public type you change in `rf-core`, `rf-archive` or `rf-nearby`. Follow changed fields through the bridge into Swift. Windows CI cannot validate that build.
- **Linux.** [rf-app](../../crates/rf-app/src/lib.rs) imports `rf_linux` as `rf_win` on Linux. Follow a changed call through both implementations and [Linux stubs](../../crates/rf-app/src/linux_stubs.rs). Keep Windows-only APIs behind the existing platform boundary. Check both the platform crate and the app on Linux.
- **Windows on ARM.** CI cross-compiles the release. Guard architecture-specific code and test the portable path. Report which machines you actually used.
