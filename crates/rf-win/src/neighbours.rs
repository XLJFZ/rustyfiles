//! Opening a file in a packaged app (Photos, Media Player) together with the files beside it, so the app's Previous and Next walk the
//! folder as they do when the file is opened from Explorer.
//!
//! WHY (issue 70, and a user on Discord, 2026-11-21, on 0.9.4: "in Windows native photos app I can't navigate to the next/previous
//! media in the same folder"). A packaged app started through `ShellExecuteEx` gets the one file. Explorer tells it the rest through
//! WinRT's launcher: `LauncherOptions.NeighboringFilesQuery`, a query over the file's folder. Files does the same. A desktop program
//! (IrfanView, VLC) reads its folder on its own and keeps going through the shell as before.

use std::path::Path;

use windows::Storage::Search::{FolderDepth, QueryOptions};
use windows::Storage::{StorageFile, StorageFolder};
use windows::System::{Launcher, LauncherOptions};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::Shell::{ASSOCF_INIT_IGNOREUNKNOWN, ASSOCSTR_PROGID, AssocQueryStringW};
use windows::core::{HSTRING, PCWSTR, PWSTR, w};
use windows_collections::IIterable;

use crate::wide::{from_wide, wide};

/// Whether the program Windows opens files of this kind with is one of Windows' own media apps (Photos, Media Player): a packaged
/// app (its ProgID is an `AppX…` one) of a family in [`walks_its_neighbours`].
///
/// WHY only those (issue 189: "Double clicking on an image opens the version info page of Pictureflect, not the image", on 0.9.5;
/// 0.9.4 opened it). Another packaged app may do anything with the launcher's activation, so it is started through the shell as
/// before.
pub fn opens_in_packaged_app(path: &Path) -> bool {
    default_packaged_aumid(path).is_some_and(|id| walks_its_neighbours(&id) && !needs_the_file_alone(&id, path))
}

/// The AppUserModelID of the packaged app Windows opens files of this kind with (`None` when that program is not a packaged one).
fn default_packaged_aumid(path: &Path) -> Option<String> {
    let ext = path.extension()?;
    let ext = wide(format!(".{}", ext.to_string_lossy()));
    let mut buf = [0u16; 260];
    let mut len = buf.len() as u32;
    let ok = unsafe { AssocQueryStringW(ASSOCF_INIT_IGNOREUNKNOWN, ASSOCSTR_PROGID, PCWSTR(ext.as_ptr()), w!("open"), Some(PWSTR(buf.as_mut_ptr())), &mut len) };
    let progid = from_wide(&buf);
    if ok.is_err() || !is_packaged_progid(&progid) {
        return None;
    }
    crate::bench::reg_string(windows::Win32::System::Registry::HKEY_CLASSES_ROOT, &format!("{progid}\\Application"), "AppUserModelID")
}

/// The packaged apps that are told about a file's neighbours: Windows' Photos (and its older version), Media Player and Movies & TV,
/// by the family of their AppUserModelID. Pure.
pub fn walks_its_neighbours(aumid: &str) -> bool {
    let family = aumid.split('!').next().unwrap_or("").to_ascii_lowercase();
    ["microsoft.windows.photos_", "microsoft.photoslegacy_", "microsoft.zunemusic_", "microsoft.zunevideo_"].iter().any(|f| family.starts_with(f))
}

/// Whether the app gets this file alone, although it is one of [`walks_its_neighbours`]: a video for Photos Legacy, the older version
/// of Photos. Pure.
///
/// WHY (issue 4368, on 1.3.1): a video opened with a double click left Photos Legacy on a blank screen. It played from "Open with",
/// and from a double click with `open_packaged_alone` on; both hand over the one file. Its pictures keep the folder, for Previous
/// and Next.
fn needs_the_file_alone(aumid: &str, path: &Path) -> bool {
    let family = aumid.split('!').next().unwrap_or("").to_ascii_lowercase();
    family.starts_with("microsoft.photoslegacy_")
        && path.extension().and_then(|e| e.to_str()).and_then(rf_core::propcols::category_of_ext) == Some(rf_core::propcols::Category::Video)
}

/// Whether Windows opens files of this kind with Photos, which takes a descending order from the folder view the shell hands it
/// (`openrules::open_in_order`).
pub fn opens_in_photos(path: &Path) -> bool {
    default_packaged_aumid(path).is_some_and(|id| follows_the_view(&id))
}

/// Photos, by the family of its AppUserModelID. Pure.
///
/// WHY only it (issue 2098): it is the app seen to walk a descending list backwards and to follow the view. Movies & TV needs the
/// helper that stays alive ([`keeps_its_query`]), and Media Player was not tried this way; both keep [`launch`].
pub fn follows_the_view(aumid: &str) -> bool {
    let family = aumid.split('!').next().unwrap_or("").to_ascii_lowercase();
    ["microsoft.windows.photos_", "microsoft.photoslegacy_"].iter().any(|f| family.starts_with(f))
}

/// Whether Windows opens files of this kind with a Photos from before 2026, which stays an empty window after [`launch`].
///
/// WHY (issues 428, 4850 and 8449): a double click left Photos 2024 empty, with the picture shown from File Explorer and from "Open
/// with". Updating Photos to 2026 helped one reporter. Another's pictures opened once downloaded ones went through the shell with the
/// list as their folder view, as from Explorer (issue 5975), so an old Photos gets every picture that way.
pub fn opens_in_old_photos(path: &Path) -> bool {
    let Some(id) = default_packaged_aumid(path) else { return false };
    let family = id.split('!').next().unwrap_or("");
    if !family.to_ascii_lowercase().starts_with("microsoft.windows.photos_") {
        return false;
    }
    let full = crate::dock::iconload::package_full_names(family);
    crate::dock::iconpick::newest_package(&full).is_some_and(|i| is_old_photos(&full[i]))
}

/// By the version in a package's full name: Photos counts by the year up to `2026.…`, then as `2608.…`. Pure.
fn is_old_photos(full_name: &str) -> bool {
    full_name.split('_').nth(1).and_then(|v| v.split('.').next()).and_then(|major| major.parse::<u32>().ok()).is_some_and(|major| major < 2026)
}

/// Whether Windows opens files of this kind with Media Player, which plays several files given to it at once as a list
/// (`openrules::open_many`).
pub fn opens_in_media_player(path: &Path) -> bool {
    default_packaged_aumid(path).is_some_and(|id| plays_a_selection(&id))
}

/// Media Player, by the family of its AppUserModelID. Pure.
///
/// WHY only it (issues 5142 and 5250): of four songs opened one by one, each with its folder, it started each and dropped it for the
/// next, and one was left; the same four given to it together, as File Explorer does, were all in its play queue. Photos opens each
/// picture with its folder on purpose (issue 2098), and Movies & TV was not tried with several files.
pub fn plays_a_selection(aumid: &str) -> bool {
    let family = aumid.split('!').next().unwrap_or("").to_ascii_lowercase();
    family.starts_with("microsoft.zunemusic_")
}

/// The apps that read the folder through the launcher's query for as long as they play, and lose it when the process that made the
/// query ends: Movies & TV. Photos lists the folder itself once that process is gone (see [`launch`]), so it stays out of this list;
/// Media Player is left as it was until it is seen to need the same. Pure.
///
/// WHY (Films et TV, 2026-12-19, rustyfiles 1.3.1, Windows 10): opened from rustyfiles, a video had no "Vidéo précédente" /
/// "Vidéo suivante"; the same launch from a process that stayed alive had both, and they walked every video of the folder.
pub fn keeps_its_query(aumid: &str) -> bool {
    let family = aumid.split('!').next().unwrap_or("").to_ascii_lowercase();
    family.starts_with("microsoft.zunevideo_")
}

/// What the helper writes on its output once the app is started, when it stays alive for an app of [`keeps_its_query`].
const LAUNCHED: &str = "launched";

/// The longest the helper stays alive for an app that is still open (a film is watched in hours, not days).
const KEEP_AT_MOST: std::time::Duration = std::time::Duration::from_secs(12 * 3600);

/// `AppX43hnxtbyyps62jhe9sqpdzxn1790zetc` is a packaged app's file type; `jpegfile` or `IrfanView.jpg` are not. Pure.
///
/// Compared as bytes: a ProgID is any text a program registered, and one that begins with letters longer than a byte (issue 1019:
/// a Chinese program's, "…立…") cut at the fourth byte fell inside a letter, and opening such a file ended rustyfiles.
pub fn is_packaged_progid(progid: &str) -> bool {
    let b = progid.as_bytes();
    b.len() > 4 && b[..4].eq_ignore_ascii_case(b"appx")
}

/// The Windows property a folder's sort column is (for the order the app walks the files in). The columns Windows has no property
/// for walk by name.
pub fn sort_property(key: rf_core::sort::SortKey) -> &'static str {
    use rf_core::sort::SortKey;
    match key {
        SortKey::Modified => "System.DateModified",
        SortKey::Created => "System.DateCreated",
        SortKey::Size => "System.Size",
        SortKey::Type => "System.ItemTypeText",
        _ => "System.ItemNameDisplay",
    }
}

/// The helper process's argument: `rustyfiles.exe --open-with-folder <file> <sort property> <1|0>`.
pub const ARG: &str = "--open-with-folder";

/// Opens `path` with its default app, telling the app about the other files of its folder in this order. `Err` leaves the opening
/// to the caller.
///
/// IN A HELPER PROCESS THAT ENDS AT ONCE, found by trying (Photos' film strip read through UI Automation): the query handed to the
/// app is an object of the process that made it, and Photos, which runs apart, could not read it from rustyfiles while rustyfiles
/// was running (one picture in its strip, from the app and from a probe kept alive 25 s after the launch). When the process that
/// made it is gone, Photos lists the folder itself, and all the pictures are there (three of three, from a probe that ended 0.1 s
/// after the launch). Explorer's own process lets Photos in; ours does not, and opening COM's door for every packaged app in the
/// whole file manager is a bigger change than this. So a copy of the program is started for the launch and ends after it.
///
/// THE PRICE (Discord, 2026-11-30; measured 2026-12-02 with `examples/photos_motw.rs`): a picture with a mark of the web (downloaded)
/// makes Photos ask "Is this file from a trusted source?" when the process that launched it has already ended (up to ~300 ms after
/// the launch); alive at 500 ms it does not ask, but then the strip has the one picture again. No wait gives both, and letting
/// packaged apps call the helper (`CoInitializeSecurity`) does not make the query readable. Open with › Photos does not ask.
pub fn launch(path: &Path, property: &str, ascending: bool) -> anyhow::Result<()> {
    use std::os::windows::process::CommandExt;
    // Issue 5076: WinRT's `StorageFile`/`StorageFolder` cannot open paths with trailing-dot/space components.
    let path = crate::wide::openable_path(path)?;
    let path = path.as_path();
    let exe = std::env::current_exe()?;
    // (only the file manager's exe answers the argument: DirectLook's would show a window)
    if !exe.file_name().is_some_and(|n| n.eq_ignore_ascii_case("rustyfiles.exe")) {
        anyhow::bail!("not the file manager's process");
    }
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    // An app of `keeps_its_query` needs the helper alive while it plays: the helper says when the app is started and stays.
    let stays = default_packaged_aumid(path).is_some_and(|id| keeps_its_query(&id));
    let mut child = std::process::Command::new(exe)
        .arg(ARG)
        .arg(path)
        .arg(property)
        .arg(if ascending { "1" } else { "0" })
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(std::process::Stdio::null())
        .stdout(if stays { std::process::Stdio::piped() } else { std::process::Stdio::null() })
        .stderr(std::process::Stdio::null())
        .spawn()?;
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    if let Some(out) = child.stdout.take() {
        // the first line, or nothing when the helper ends first (then its exit code says how the launch went, below)
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            use std::io::BufRead;
            let mut line = String::new();
            let _ = std::io::BufReader::new(out).read_line(&mut line);
            let _ = tx.send(line);
        });
        match rx.recv_timeout(std::time::Duration::from_secs(20)) {
            // the helper keeps running on its own (dropping a Child does not end its process)
            Ok(line) if line.trim() == LAUNCHED => {
                keep_only(child);
                return Ok(());
            }
            Ok(_) => {}
            Err(_) => {
                let _ = child.kill();
                anyhow::bail!("the helper did not start the app");
            }
        }
    }
    loop {
        if let Some(status) = child.try_wait()? {
            return if status.success() { Ok(()) } else { Err(anyhow::anyhow!("the helper ended with {status}")) };
        }
        if std::time::Instant::now() > until {
            let _ = child.kill();
            anyhow::bail!("the helper did not end");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// Keeps this helper as the one that stays alive, and ends the one before it: the app has one window, and the file it was just given
/// came with a query of its own, so nothing reads the older one any more.
///
/// WHY: Windows may keep a closed Movies & TV suspended instead of ending it (seen 40 minutes after its window was closed), so a
/// helper that waits for the app's process can outlive the window, and there would be one more of them for every video opened.
fn keep_only(helper: std::process::Child) {
    static KEPT: std::sync::Mutex<Option<std::process::Child>> = std::sync::Mutex::new(None);
    let before = KEPT.lock().unwrap_or_else(|p| p.into_inner()).replace(helper);
    if let Some(mut before) = before {
        // (one that has already ended says so here, which is as good)
        let _ = before.kill();
    }
}

/// The helper process (`ARG`): launches and returns its exit code; the process must end right after.
pub fn helper_main() -> i32 {
    let args: Vec<std::ffi::OsString> = std::env::args_os().collect();
    let (Some(path), Some(property), Some(asc)) = (args.get(2), args.get(3), args.get(4)) else { return 2 };
    let property = property.to_string_lossy();
    let path = Path::new(path);
    let family = default_packaged_aumid(path).filter(|id| keeps_its_query(id)).map(|id| id.split('!').next().unwrap_or("").to_ascii_lowercase());
    match launch_and_hold(path, &property, asc.to_string_lossy() == "1", family) {
        Ok(()) => 0,
        Err(_) => 1,
    }
}

/// The launch itself, from this process (its query lives here: see [`launch`]).
pub fn launch_in_this_process(path: &Path, property: &str, ascending: bool) -> anyhow::Result<()> {
    let path = crate::wide::openable_path(path)?;
    launch_and_hold(&path, property, ascending, None)
}

/// [`launch_in_this_process`]; with the package family of an app of [`keeps_its_query`], the query is then kept alive (and the
/// launch told to the file manager, [`LAUNCHED`]) until that app has closed, or [`KEEP_AT_MOST`].
fn launch_and_hold(path: &Path, property: &str, ascending: bool, family: Option<String>) -> anyhow::Result<()> {
    let (path, property) = (path.to_path_buf(), property.to_string());
    std::thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let r = launch_here(&path, &property, ascending).map(|held| {
            if let Some(family) = family {
                use std::io::Write;
                let mut out = std::io::stdout();
                let _ = writeln!(out, "{LAUNCHED}");
                let _ = out.flush();
                wait_for_app(&family);
            }
            drop(held);
        });
        unsafe { CoUninitialize() };
        r
    })
    .join()
    .map_err(|_| anyhow::anyhow!("the launcher's thread panicked"))?
}

/// The order to walk the folder in when Windows will not sort a folder by `property`. `None`: it sorts by this one. Pure.
///
/// WHY (2026-12-19, Windows 10): a query sorted by `System.DateCreated` or `System.ItemTypeText` is made without a word, then fails
/// with 0x80070057 as soon as its files are read, in every folder tried. The launch then failed and the file opened alone, in a
/// folder listed by date created. Date modified is the nearest order Windows does give.
fn order_instead_of(property: &str) -> Option<&'static str> {
    match property {
        "System.DateCreated" => Some("System.DateModified"),
        "System.ItemTypeText" => Some("System.ItemNameDisplay"),
        _ => None,
    }
}

/// The query over the folder's files in this order, or in the one of [`order_instead_of`] when Windows refuses it.
fn folder_query(dir: &Path, property: &str, ascending: bool) -> anyhow::Result<windows::Storage::Search::StorageFileQueryResult> {
    let query = query_sorted(dir, property, ascending)?;
    let Some(instead) = order_instead_of(property) else { return Ok(query) };
    // (only reading it tells)
    if query.GetFilesAsync(0, 1).and_then(|files| files.join()).is_ok() {
        return Ok(query);
    }
    query_sorted(dir, instead, ascending)
}

fn query_sorted(dir: &Path, property: &str, ascending: bool) -> anyhow::Result<windows::Storage::Search::StorageFileQueryResult> {
    let folder = StorageFolder::GetFolderFromPathAsync(&HSTRING::from(dir.as_os_str()))?.join()?;
    let no_filter: IIterable<HSTRING> = Vec::<HSTRING>::new().into();
    let options = QueryOptions::CreateCommonFileQuery(windows::Storage::Search::CommonFileQuery::DefaultQuery, &no_filter)?;
    options.SetFolderDepth(FolderDepth::Shallow)?;
    let order = options.SortOrder()?;
    order.Clear()?;
    order.Append(&windows::Storage::Search::SortEntry { PropertyName: HSTRING::from(property), AscendingOrder: ascending })?;
    Ok(folder.CreateFileQueryWithOptions(&options)?)
}

fn launch_here(path: &Path, property: &str, ascending: bool) -> anyhow::Result<(LauncherOptions, windows::Storage::Search::StorageFileQueryResult)> {
    let dir = path.parent().ok_or_else(|| anyhow::anyhow!("no folder"))?;
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))?.join()?;
    let query = folder_query(dir, property, ascending)?;
    let launch = LauncherOptions::new()?;
    launch.SetNeighboringFilesQuery(&query)?;
    if Launcher::LaunchFileWithOptionsAsync(&file, &launch)?.join()? {
        Ok((launch, query))
    } else {
        anyhow::bail!("the launcher said no")
    }
}

/// Waits until the app of this package family (lower case, `name_publisherid`) has closed: finds its process (it may still be
/// starting), then waits on it, for at most [`KEEP_AT_MOST`]. An app that cannot be found is given a minute.
fn wait_for_app(family: &str) {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
    let find = || -> Option<u32> {
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
            let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut found = None;
            let mut more = Process32FirstW(snap, &mut e).is_ok();
            while more {
                let pid = e.th32ProcessID;
                if crate::dock::identity::process_aumid(pid).is_some_and(|id| id.to_ascii_lowercase().starts_with(family)) {
                    found = Some(pid);
                    break;
                }
                more = Process32NextW(snap, &mut e).is_ok();
            }
            let _ = CloseHandle(snap);
            found
        }
    };
    let looking_until = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let pid = loop {
        if let Some(pid) = find() {
            break Some(pid);
        }
        if std::time::Instant::now() > looking_until {
            break None;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    };
    let Some(pid) = pid else {
        std::thread::sleep(std::time::Duration::from_secs(60));
        return;
    };
    unsafe {
        match OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            Ok(h) => {
                // WAIT_TIMEOUT: still open after KEEP_AT_MOST; the query goes with this process either way
                let _ = WaitForSingleObject(h, KEEP_AT_MOST.as_millis() as u32);
                let _ = CloseHandle(h);
            }
            Err(_) => std::thread::sleep(std::time::Duration::from_secs(60)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Issues 428, 4850 and 8449: the versions reported empty, and those seen to show the picture.
    #[test]
    fn a_photos_from_before_2026_is_old() {
        let full = |v: &str| format!("Microsoft.Windows.Photos_{v}_x64__8wekyb3d8bbwe");
        assert!(is_old_photos(&full("2024.11010.23003.0")));
        assert!(is_old_photos(&full("24.24070.23002.0")));
        assert!(!is_old_photos(&full("2026.11090.22001.0")));
        assert!(!is_old_photos(&full("2608.1401.21.0")));
        assert!(!is_old_photos("Microsoft.Windows.Photos"), "a version that cannot be read changes nothing");
    }

    #[test]
    fn only_an_appx_progid_is_a_packaged_app() {
        assert!(is_packaged_progid("AppX43hnxtbyyps62jhe9sqpdzxn1790zetc"));
        assert!(is_packaged_progid("appx6eg8h5sxqq90pv53845wmnbewywdqq5h"));
        assert!(!is_packaged_progid("jpegfile"));
        assert!(!is_packaged_progid("IrfanView.jpg"));
        assert!(!is_packaged_progid("AppX"));
        assert!(!is_packaged_progid(""));
        // (issue 1019: these ended the program, cut inside a letter)
        assert!(!is_packaged_progid("嘉立创EDA.eprj2"));
        assert!(!is_packaged_progid("a立创"));
        assert!(!is_packaged_progid("立"));
        assert!(walks_its_neighbours("Microsoft.Windows.Photos_8wekyb3d8bbwe!App"));
        assert!(walks_its_neighbours("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"));
        assert!(!walks_its_neighbours("57469Pictureflect.PictureflectPhotoViewer_xxxx!App"), "another app opens through the shell");
        assert!(!walks_its_neighbours(""));
    }

    #[test]
    fn photos_legacy_gets_a_video_without_its_folder() {
        const LEGACY: &str = "Microsoft.PhotosLegacy_8wekyb3d8bbwe!App";
        assert!(needs_the_file_alone(LEGACY, Path::new(r"C:\v\clip.mp4")));
        assert!(needs_the_file_alone("microsoft.photoslegacy_8wekyb3d8bbwe!App", Path::new(r"C:\v\CLIP.WMV")), "the letter case does not matter");
        assert!(!needs_the_file_alone(LEGACY, Path::new(r"C:\v\photo.jpg")), "pictures keep Previous and Next");
        assert!(!needs_the_file_alone(LEGACY, Path::new(r"C:\v\clip")), "a name without an extension is no video");
        for other in ["Microsoft.Windows.Photos_8wekyb3d8bbwe!App", "Microsoft.ZuneVideo_8wekyb3d8bbwe!Microsoft.ZuneVideo", "Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"] {
            assert!(!needs_the_file_alone(other, Path::new(r"C:\v\clip.mp4")), "{other} still gets the folder");
        }
    }

    #[test]
    fn only_media_player_plays_a_selection() {
        assert!(plays_a_selection("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"));
        assert!(!plays_a_selection("Microsoft.Windows.Photos_8wekyb3d8bbwe!App"), "Photos opens each picture with its folder");
        assert!(!plays_a_selection("Microsoft.ZuneVideo_8wekyb3d8bbwe!Microsoft.ZuneVideo"));
        assert!(!plays_a_selection(""));
    }

    #[test]
    fn only_photos_follows_the_folder_view() {
        assert!(follows_the_view("Microsoft.Windows.Photos_8wekyb3d8bbwe!App"));
        assert!(follows_the_view("microsoft.photoslegacy_8wekyb3d8bbwe!App"), "the older version, in any letter case");
        assert!(!follows_the_view("Microsoft.ZuneVideo_8wekyb3d8bbwe!Microsoft.ZuneVideo"), "Movies & TV needs the helper that stays alive");
        assert!(!follows_the_view("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"), "Media Player is left as it was");
        assert!(!follows_the_view(""));
    }

    #[test]
    fn only_movies_and_tv_keeps_the_helper_alive() {
        assert!(keeps_its_query("Microsoft.ZuneVideo_8wekyb3d8bbwe!Microsoft.ZuneVideo"));
        assert!(keeps_its_query("microsoft.zunevideo_8wekyb3d8bbwe!Microsoft.ZuneVideo"), "the id's case does not matter");
        assert!(!keeps_its_query("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"), "Media Player is left as it was");
        assert!(!keeps_its_query("Microsoft.Windows.Photos_8wekyb3d8bbwe!App"), "Photos needs the helper gone to list the folder");
        assert!(!keeps_its_query("Microsoft.PhotosLegacy_8wekyb3d8bbwe!App"));
        assert!(!keeps_its_query("57469Pictureflect.PictureflectPhotoViewer_xxxx!App"));
        assert!(!keeps_its_query(""));
        // every app that keeps the helper is one that is told about the folder
        assert!(walks_its_neighbours("Microsoft.ZuneVideo_8wekyb3d8bbwe!Microsoft.ZuneVideo"));
    }

    /// Whatever column the list is sorted by, the app is given a query it can read every file of the folder from. Opens nothing.
    #[test]
    fn every_sort_column_gives_a_query_with_the_whole_folder() {
        use rf_core::sort::SortKey;
        let dir = std::env::temp_dir().join(format!("rf-neighbours-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for n in ["a.mp4", "b.mp4", "c.mp4"] {
            std::fs::write(dir.join(n), n).unwrap();
        }
        let at = dir.clone();
        let counts = std::thread::spawn(move || {
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            [SortKey::Name, SortKey::Modified, SortKey::Created, SortKey::Size, SortKey::Type].map(|key| {
                let property = sort_property(key);
                let count = folder_query(&at, property, true).and_then(|q| Ok(q.GetFilesAsync(0, 10)?.join()?.Size()?));
                (property, count.map_err(|e| format!("{e:#}")))
            })
        })
        .join()
        .unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        for (property, count) in counts {
            assert_eq!(count, Ok(3), "{property}");
        }
    }

    /// Opens a picture in its default app with its folder from this process, which ends right after (as the helper does)
    /// (`RF_NEIGHBOUR_FILE=<a picture>`), for a look at the app's film strip.
    /// `cargo test -p rf-win --lib neighbours::tests::open_with_folder -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn open_with_folder() {
        let Ok(f) = std::env::var("RF_NEIGHBOUR_FILE") else { return };
        let p = Path::new(&f);
        println!("packaged: {}", opens_in_packaged_app(p));
        println!("{:?}", launch_in_this_process(p, sort_property(rf_core::sort::SortKey::Name), true));
    }

    /// Which file types this PC opens in an app that is told about the neighbours. A look: `-- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn which_types_walk_their_folder_here() {
        for ext in ["jpg", "png", "heic", "mp4", "mp3", "pdf", "txt"] {
            println!("{ext}: {}", opens_in_packaged_app(Path::new(&format!("x.{ext}"))));
        }
    }
}
