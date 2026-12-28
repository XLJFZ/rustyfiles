//! Thumbnails of a phone's photos over USB (MTP): finds a portable device under This PC, walks to its `DCIM\Camera`, and asks
//! for thumbnails of its pictures and videos the way the program does (`thumbs::get_image` / a `ThumbPool` with the item's
//! parsing name). Prints each answer and whether it is the picture or only the type's icon. Only looks: nothing is copied or
//! changed. `cargo run -p rf-win --example phone_thumbs -- [device name part] [count] [skip] [pics|videos|all] [pool workers] [px]`
//! (pool workers 0: one call after the other, as the preview's lane makes them; px: the size asked, 256 by default).
//! `... -- raw <device name part> <file name>...`: those files of `DCIM\Camera` asked of the shell directly, with no time limit.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rf_win::shellfolder::{self, ShellChild};
use rf_win::thumbs::{self, Kind, Request, ThumbPool};

fn children(parsing: &str) -> Vec<ShellChild> {
    let mut got = Vec::new();
    if let Err(e) = shellfolder::list(parsing, &|| false, &mut |b| got.extend(b)) {
        println!("  could not list {parsing}: {e:#}");
    }
    got
}

fn child_named<'a>(kids: &'a [ShellChild], names: &[&str]) -> Option<&'a ShellChild> {
    names.iter().find_map(|n| kids.iter().find(|c| c.is_folder && c.name.eq_ignore_ascii_case(n)))
}

fn by_name_binds(parsing: &str) -> bool {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    use windows::Win32::UI::Shell::{IShellItem, SHCreateItemFromParsingName};
    let w: Vec<u16> = parsing.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        SHCreateItemFromParsingName::<_, _, IShellItem>(windows::core::PCWSTR(w.as_ptr()), None).is_ok()
    }
}

/// The child of `item` the shell shows as `name`.
fn child(item: &windows::Win32::UI::Shell::IShellItem, name: &str) -> Option<windows::Win32::UI::Shell::IShellItem> {
    use windows::Win32::UI::Shell::{BHID_EnumItems, IEnumShellItems, IShellItem, SIGDN_NORMALDISPLAY};
    let en: IEnumShellItems = unsafe { item.BindToHandler(None, &BHID_EnumItems).ok()? };
    loop {
        let mut buf: [Option<IShellItem>; 1] = Default::default();
        let mut got = 0u32;
        let _ = unsafe { en.Next(&mut buf, Some(&mut got)) };
        let c = buf[0].take().filter(|_| got == 1)?;
        let shown = unsafe { c.GetDisplayName(SIGDN_NORMALDISPLAY).ok().and_then(|p| p.to_string().ok()) };
        if shown.is_some_and(|s| s.eq_ignore_ascii_case(name)) {
            return Some(c);
        }
    }
}

/// `raw <device part> <file name>...`: each file of `DCIM\Camera` asked of the shell directly, with no time limit (how long a
/// picture the shell has not made before really takes over USB).
fn raw(device: &str, names: &[String]) {
    use windows::Win32::Foundation::SIZE;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    use windows::Win32::UI::Shell::{IShellItem, IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF, SIIGBF_RESIZETOFIT, SIIGBF_THUMBNAILONLY};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let pc: Vec<u16> = shellfolder::THIS_PC.encode_utf16().chain(std::iter::once(0)).collect();
    let pc: IShellItem = unsafe { SHCreateItemFromParsingName(windows::core::PCWSTR(pc.as_ptr()), None) }.expect("This PC");
    let name = shellfolder::devices().into_iter().find(|d| d.name.to_lowercase().contains(device)).expect("the device").name;
    let phone = child(&pc, &name).expect("the device under This PC");
    // (the phone's first storage: its internal one)
    let en: windows::Win32::UI::Shell::IEnumShellItems = unsafe { phone.BindToHandler(None, &windows::Win32::UI::Shell::BHID_EnumItems) }.expect("storages");
    let mut buf: [Option<IShellItem>; 1] = Default::default();
    let _ = unsafe { en.Next(&mut buf, None) };
    let storage = buf[0].take().expect("a storage");
    let camera = child(&storage, "DCIM").and_then(|d| child(&d, "Camera")).expect("DCIM\\Camera");
    for n in names {
        let Some(item) = child(&camera, n) else {
            println!("- {n}: not found");
            continue;
        };
        let f: IShellItemImageFactory = windows::core::Interface::cast(&item).expect("an image factory");
        let t = Instant::now();
        let r = unsafe { f.GetImage(SIZE { cx: 256, cy: 256 }, SIIGBF(SIIGBF_THUMBNAILONLY.0 | SIIGBF_RESIZETOFIT.0)) };
        println!("- {n}: {} after {} ms", if r.is_ok() { "a thumbnail" } else { "no thumbnail" }, t.elapsed().as_millis());
    }
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("raw") {
        let args: Vec<String> = std::env::args().skip(2).collect();
        return raw(&args[0].to_lowercase(), &args[1..]);
    }
    let arg = |i: usize| std::env::args().nth(i).unwrap_or_default();
    let want = arg(1).to_lowercase();
    let count: usize = arg(2).parse().unwrap_or(5);
    let skip: usize = arg(3).parse().unwrap_or(0);
    let filter = if arg(4).is_empty() { "pics".to_string() } else { arg(4) };
    let workers: usize = arg(5).parse().unwrap_or(0);
    let px: u32 = arg(6).parse().unwrap_or(256);
    let devices = shellfolder::devices();
    println!("devices: {:?}", devices.iter().map(|d| &d.name).collect::<Vec<_>>());
    let Some(device) = devices.iter().find(|d| want.is_empty() || d.name.to_lowercase().contains(&want)) else {
        println!("no portable device under This PC (is the phone connected, unlocked and in file transfer mode?)");
        std::process::exit(2);
    };
    println!("device: {} = {}", device.name, device.parsing);
    let storages = children(&device.parsing);
    println!("storages: {:?}", storages.iter().map(|s| &s.name).collect::<Vec<_>>());
    let Some(camera) = storages.iter().find_map(|s| {
        let dcim = children(&s.parsing);
        let dcim = child_named(&dcim, &["DCIM"])?;
        let kids = children(&dcim.parsing);
        child_named(&kids, &["Camera"]).cloned()
    }) else {
        println!("no DCIM\\Camera on the device (a locked phone shows no storage)");
        std::process::exit(3);
    };
    println!("camera: {}", camera.parsing);
    let t = Instant::now();
    let items = children(&camera.parsing);
    let is = |c: &ShellChild, exts: &[&str]| exts.iter().any(|x| c.name.to_lowercase().ends_with(x));
    let (pics, vids) = (&[".jpg", ".jpeg", ".heic", ".png", ".dng"][..], &[".mp4", ".mov", ".3gp"][..]);
    println!(
        "{} items listed in {} ms ({} pictures, {} videos)",
        items.len(),
        t.elapsed().as_millis(),
        items.iter().filter(|c| is(c, pics)).count(),
        items.iter().filter(|c| is(c, vids)).count()
    );
    let chosen: Vec<&ShellChild> = items
        .iter()
        .filter(|c| !c.is_folder)
        .filter(|c| match filter.as_str() {
            "videos" => is(c, vids),
            "all" => is(c, pics) || is(c, vids),
            _ => is(c, pics),
        })
        .skip(skip)
        .take(count)
        .collect();
    if let Some(first) = chosen.first() {
        println!("by name, the shell takes the parsing name back: {} (the folder's: {})", by_name_binds(&first.parsing), by_name_binds(&camera.parsing));
    }
    let icon = chosen.first().and_then(|p| thumbs::get_image(Path::new(&p.parsing), 256, Kind::Icon).ok());
    let looks_right = |b: &thumbs::Bgra| {
        let is_icon = icon.as_ref().is_some_and(|i| i.width == b.width && i.height == b.height && i.data == b.data);
        !is_icon && b.width > 0 && b.height > 0 && b.data.chunks_exact(4).any(|px| px[3] > 0)
    };
    let started = Instant::now();
    let mut good = 0;
    if workers == 0 {
        for p in &chosen {
            let t = Instant::now();
            let r = thumbs::get_image(Path::new(&p.parsing), px, Kind::Thumbnail);
            let ms = t.elapsed().as_millis();
            match r {
                Ok(b) => {
                    let ok = looks_right(&b);
                    good += usize::from(ok);
                    println!("- {}: {}x{} in {ms} ms{}", p.name, b.width, b.height, if ok { "" } else { " = THE TYPE'S ICON" });
                }
                Err(e) => println!("- {}: error after {ms} ms: {e:#}", p.name),
            }
        }
    } else {
        // as the program's tiles ask: every request at once to a pool of `workers`
        let (tx, rx) = crossbeam_channel::unbounded();
        let pool = ThumbPool::new(workers, move |r| {
            let _ = tx.send(r);
        });
        for (i, p) in chosen.iter().enumerate() {
            pool.request(Request::new(i as u64, PathBuf::from(&p.parsing), px, Kind::Thumbnail));
        }
        for _ in 0..chosen.len() {
            let Ok(r) = rx.recv_timeout(Duration::from_secs(120)) else {
                println!("no answer within two minutes");
                break;
            };
            let name = &chosen[r.key as usize].name;
            match r.image {
                Some(b) => {
                    let ok = looks_right(&b);
                    good += usize::from(ok);
                    println!("- {name}: {}x{} waited {} ms, took {} ms{}", b.width, b.height, r.waited.as_millis(), r.took.as_millis(), if ok { "" } else { " = THE TYPE'S ICON" });
                }
                None => println!("- {name}: NO PICTURE (dropped {}) waited {} ms, took {} ms", r.dropped, r.waited.as_millis(), r.took.as_millis()),
            }
        }
    }
    println!("{good} of {} got a thumbnail in {} ms", chosen.len(), started.elapsed().as_millis());
    std::process::exit(if !chosen.is_empty() && good == chosen.len() { 0 } else { 1 });
}
