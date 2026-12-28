//! Network places on a KDE desktop through KIOFuse: `org.kde.KIOFuse.VFS.mountUrl` shows a KIO address (`smb://server`) as an
//! ordinary folder under `$XDG_RUNTIME_DIR/kio-fuse-XXXXXX/<scheme>/<server>/…`. Logins are the ones KDE already has: KIOFuse
//! asks for none itself. Asked over D-Bus with `busctl`, as gvfs.rs runs `gio`. GVfs stays the way everywhere else.
//!
//! KIOFuse has no way to unmount one place, so these have no "Disconnect".

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// An address's scheme as rustyfiles takes it, and as KIO names it.
const SCHEMES: [(&str, &str); 4] = [("smb", "smb"), ("nfs", "nfs"), ("dav", "webdav"), ("davs", "webdavs")];

/// The start of the name of KIOFuse's mount folder in `$XDG_RUNTIME_DIR`.
const MOUNT_PREFIX: &str = "kio-fuse-";

/// How long a mount may take.
const MOUNT_LIMIT: Duration = Duration::from_secs(300);

/// Whether this desktop is KDE, whose own tools are then asked first.
fn on_kde() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.split(':').any(|n| n.eq_ignore_ascii_case("KDE")))
}

/// `uri` as KIO takes it, or `None` for a scheme left to GVfs.
fn kio_url(uri: &str) -> Option<String> {
    let (scheme, rest) = uri.trim().split_once("://")?;
    let (_, kio) = SCHEMES.iter().find(|(s, _)| s.eq_ignore_ascii_case(scheme))?;
    Some(format!("{kio}://{rest}"))
}

/// Whether the address holds a password (`smb://me:secret@nas`): it would show in the process list.
fn has_password(uri: &str) -> bool {
    let authority = uri.split_once("://").map_or("", |(_, r)| r).split('/').next().unwrap_or("");
    authority.rsplit_once('@').is_some_and(|(user, _)| user.contains(':'))
}

/// The folder in `busctl --json=short`'s answer.
fn reply_path(json: &str) -> Option<PathBuf> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let path = PathBuf::from(v.get("data")?.get(0)?.as_str()?);
    path.is_absolute().then_some(path)
}

/// Whether busctl's error says there is no KIOFuse on this computer.
fn is_unavailable(err: &str) -> bool {
    err.contains("was not provided by any .service files") || err.contains("ServiceUnknown") || err.contains("not activatable")
}

/// How long the first reading of a mounted folder may take.
const READ_LIMIT: Duration = Duration::from_secs(30);

/// Reads the folder once: KIOFuse gives one even to a server that then refuses to be read. On a thread of its own, as a
/// server that does not answer holds the reading.
pub(crate) fn first_read(dir: PathBuf) -> std::io::Result<()> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(std::fs::read_dir(dir).and_then(|mut d| d.next().transpose().map(|_| ())));
    });
    rx.recv_timeout(READ_LIMIT).unwrap_or_else(|_| Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "the server did not answer in time")))
}

/// Mounts `uri` through KIOFuse. `Ok(None)`: not for KIO (not KDE, another scheme, no KIOFuse), so GVfs is asked.
/// Blocking: run it off the UI thread.
pub fn mount(uri: &str) -> anyhow::Result<Option<PathBuf>> {
    let Some(url) = kio_url(uri).filter(|_| on_kde()) else { return Ok(None) };
    anyhow::ensure!(!has_password(&url), "leave the password out of the address: it would show in the process list");
    let timeout = format!("--timeout={}", MOUNT_LIMIT.as_secs());
    let out = Command::new("busctl")
        .args(["--user", "--json=short", &timeout, "call", "org.kde.KIOFuse", "/org/kde/KIOFuse", "org.kde.KIOFuse.VFS", "mountUrl", "s", &url])
        .stdin(Stdio::null())
        .output();
    let out = match out {
        Ok(o) => o,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => anyhow::bail!("busctl: {e}"),
    };
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        if is_unavailable(&err) {
            return Ok(None);
        }
        anyhow::bail!("{uri}: {}", err.trim().rsplit(": ").next().unwrap_or("could not connect"));
    }
    let dir = reply_path(&String::from_utf8_lossy(&out.stdout)).ok_or_else(|| anyhow::anyhow!("{uri}: KIOFuse gave no folder"))?;
    // (KIOFuse answers with a folder even for a share the server does not have)
    match first_read(dir.clone()) {
        Ok(()) => Ok(Some(dir)),
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => anyhow::bail!("{uri}: the server refused access; sign in to it once in Dolphin, then try again"),
        Err(e) => anyhow::bail!("{uri}: {e}"),
    }
}

/// `$XDG_RUNTIME_DIR`, where KIOFuse makes its mount folder.
fn runtime_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty()).map(PathBuf::from)
}

fn is_under(runtime: &Path, p: &Path) -> bool {
    let first = p.strip_prefix(runtime).ok().and_then(|r| r.components().next());
    first.is_some_and(|c| c.as_os_str().to_string_lossy().starts_with(MOUNT_PREFIX))
}

/// Whether `p` is inside a KIOFuse mount (a network folder: slower, and not watched).
pub fn is_mounted_path(p: &Path) -> bool {
    runtime_dir().is_some_and(|r| is_under(&r, p))
}

/// The server's name without the user it was reached as.
fn host(authority: &str) -> &str {
    authority.rsplit_once('@').map_or(authority, |(_, h)| h)
}

fn label_under(runtime: &Path, p: &Path) -> Option<String> {
    if !is_under(runtime, p) {
        return None;
    }
    let parts: Vec<_> = p.strip_prefix(runtime).ok()?.iter().map(|c| c.to_string_lossy()).collect();
    match parts.as_slice() {
        [_, _, server] => Some(host(server).to_string()),
        [_, _, server, share] => Some(format!("{share} on {}", host(server))),
        _ => None,
    }
}

/// The readable name of a mounted server or share; `None` for any other path. From the path alone.
pub fn mount_label(p: &Path) -> Option<String> {
    label_under(&runtime_dir()?, p)
}

/// The server's folder, its scheme as rustyfiles takes it, and the folders below it.
fn split(runtime: &Path, p: &Path) -> Option<(PathBuf, &'static str, Vec<String>)> {
    if !is_under(runtime, p) {
        return None;
    }
    let mut parts = p.strip_prefix(runtime).ok()?.iter();
    let (mount, kio, server) = (parts.next()?, parts.next()?, parts.next()?);
    let (scheme, _) = SCHEMES.iter().find(|(_, k)| kio == std::ffi::OsStr::new(k))?;
    let rest = parts.map(|c| c.to_string_lossy().into_owned()).collect();
    Some((runtime.join(mount).join(kio).join(server), scheme, rest))
}

fn address_under(runtime: &Path, p: &Path) -> Option<String> {
    let (server, scheme, rest) = split(runtime, p)?;
    let authority = server.file_name()?.to_string_lossy().into_owned();
    // (only what an address would read as its own; the rest stays as the folder is named)
    let folders: String = rest.iter().map(|f| format!("/{}", f.replace('%', "%25").replace('#', "%23").replace('?', "%3F"))).collect();
    Some(format!("{scheme}://{authority}{folders}"))
}

/// The address of a folder of a mount (`smb://me@nas/docs`), which typed again opens the same folder.
pub fn address(p: &Path) -> Option<String> {
    address_under(&runtime_dir()?, p)
}

fn crumbs_under(runtime: &Path, p: &Path) -> Option<Vec<(String, PathBuf)>> {
    let (server, _, rest) = split(runtime, p)?;
    let name = host(&server.file_name()?.to_string_lossy()).to_string();
    let mut at = server.clone();
    let below = rest.into_iter().map(|folder| {
        at.push(&folder);
        (folder, at.clone())
    });
    Some(std::iter::once((name, server)).chain(below).collect())
}

/// One crumb per level from the server down, for a folder of a mount; `None` for any other path.
pub fn crumbs(p: &Path) -> Option<Vec<(String, PathBuf)>> {
    crumbs_under(&runtime_dir()?, p)
}

/// The sub-folders of `dir`; none when it cannot be read.
fn folders(dir: &Path) -> impl Iterator<Item = PathBuf> {
    std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir())
}

fn mounts_under(runtime: &Path) -> Vec<(String, PathBuf)> {
    let mut out: Vec<(String, PathBuf)> = folders(runtime)
        .filter(|p| is_under(runtime, p))
        .flat_map(|root| SCHEMES.iter().flat_map(move |(_, kio)| folders(&root.join(kio)).collect::<Vec<_>>()))
        .filter_map(|server| Some((host(&server.file_name()?.to_string_lossy()).to_string(), server.clone())))
        .collect();
    out.sort_by(|a, b| rf_core::sort::natural_cmp(&a.0, &b.0));
    out
}

/// The servers KIOFuse has mounted, by name, each with its folder (their shares are inside).
pub fn mounts() -> Vec<(String, PathBuf)> {
    runtime_dir().map(|r| mounts_under(&r)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const RUN: &str = "/run/user/1000";

    #[test]
    fn addresses_are_named_as_kio_names_them() {
        assert_eq!(kio_url("smb://nas/docs").as_deref(), Some("smb://nas/docs"));
        assert_eq!(kio_url(" SMB://Nas/Docs ").as_deref(), Some("smb://Nas/Docs"));
        assert_eq!(kio_url("dav://cloud/x").as_deref(), Some("webdav://cloud/x"));
        assert_eq!(kio_url("davs://cloud/x").as_deref(), Some("webdavs://cloud/x"));
        assert_eq!(kio_url("afp://mac/x"), None, "KIO has no AFP: GVfs keeps it");
        assert_eq!(kio_url("/home/me"), None);
    }

    #[test]
    fn a_password_written_in_the_address_is_seen() {
        assert!(has_password("smb://me:secret@nas/docs"));
        assert!(!has_password("smb://me@nas:445/docs"));
        assert!(!has_password("smb://nas/a:b@c"));
    }

    #[test]
    fn the_folder_is_read_from_busctl_s_answer() {
        let reply = r#"{"type":"s","data":["/run/user/1000/kio-fuse-ab/smb/nas/Été"]}"#;
        assert_eq!(reply_path(reply), Some(PathBuf::from("/run/user/1000/kio-fuse-ab/smb/nas/Été")));
        assert_eq!(reply_path(r#"{"type":"s","data":["relative"]}"#), None);
        assert_eq!(reply_path("nonsense"), None);
    }

    #[test]
    fn only_a_missing_service_falls_back_to_gvfs() {
        assert!(is_unavailable("Call failed: The name org.kde.KIOFuse was not provided by any .service files"));
        assert!(!is_unavailable("Call failed: KIOFuse failed to mount smb://x/y: No such file or directory"));
    }

    #[test]
    fn a_path_under_the_mount_is_told_apart() {
        let run = Path::new(RUN);
        assert!(is_under(run, Path::new("/run/user/1000/kio-fuse-ab/smb/nas")));
        assert!(!is_under(run, Path::new("/run/user/1000/gvfs/x")));
        assert!(!is_under(run, Path::new("/home/me/kio-fuse-ab")));
    }

    #[test]
    fn servers_and_shares_get_readable_names() {
        let run = Path::new(RUN);
        let name = |p: &str| label_under(run, &run.join(p));
        assert_eq!(name("kio-fuse-ab/smb/nas").as_deref(), Some("nas"));
        assert_eq!(name("kio-fuse-ab/smb/me@nas/docs").as_deref(), Some("docs on nas"));
        assert_eq!(name("kio-fuse-ab/smb/nas/docs/sub"), None);
        assert_eq!(name("kio-fuse-ab/smb"), None);
        assert_eq!(name("gvfs/a/b"), None);
    }

    #[test]
    fn mounted_servers_are_listed_from_the_folders() {
        let run = std::env::temp_dir().join(format!("rf-kio-test-{}", std::process::id()));
        std::fs::create_dir_all(run.join("kio-fuse-ab/smb/me@nas")).unwrap();
        std::fs::create_dir_all(run.join("other/smb/no")).unwrap();
        let found = mounts_under(&run);
        std::fs::remove_dir_all(&run).unwrap();
        assert_eq!(found, vec![("nas".to_string(), run.join("kio-fuse-ab/smb/me@nas"))]);
    }

    /// Needs a KDE session and a server: `RF_KIO_TEST=smb://server cargo test -p rf-linux kio -- --ignored`.
    #[test]
    #[ignore]
    fn a_real_server_mounts_and_a_missing_share_fails() {
        let Ok(server) = std::env::var("RF_KIO_TEST") else { return };
        let dir = mount(&server).unwrap().expect("KIOFuse on KDE");
        assert!(dir.is_dir() && is_mounted_path(&dir), "{}", dir.display());
        assert!(mount_label(&dir).is_some());
        assert!(mounts().iter().any(|(_, p)| *p == dir), "{:?}", mounts());
        assert!(mount(&format!("{server}/rf-no-such-share")).is_err());
    }
}
