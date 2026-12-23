//! Whether the server behind a network folder answers at all, asked quickly before the folder is read.
//!
//! A share on a server that is asleep, switched off or gone keeps a listing waiting for Windows' own SMB timeout: about 21 s here
//! (measured on 2026-11-23 against an address nobody answers), up to a minute elsewhere. A TCP connection to the server's SMB port
//! answers or not within a couple of seconds, so the folder says "the server does not answer" at once instead.
//!
//! Only plain servers are asked: `\\wsl$`, `\\wsl.localhost`, `\\tsclient` (redirectors, not TCP servers), WebDAV names
//! (`\\host@SSL\...`) and the local machine go straight to the listing. A name that does not resolve goes to the listing too: Windows
//! then gives its own error. A server reached only over SMB over QUIC (UDP) would read as silent; pressing F5 a few seconds later
//! asks again.
//!
//! A network drive that is not an SMB share is never asked. Cloud drives mounted through WinFsp (Filen, rclone) are network drives
//! of a server name that exists nowhere (`\\Filen\Filen`): no machine has that name, Windows spends 2 to 4 seconds finding that
//! out (measured here: 2.3 s and 3.7 s), the limit passed meanwhile and the drive read as "the server does not answer" (0.9.9, a
//! Discord report: "I can't open my network drive with rustyfiles"). Two things keep that from happening: a drive letter is asked
//! only when the SMB redirector serves it ([`smb_device`]), and a lookup that is still running at the limit is not an answer of
//! "silent" ([`ask`]).

use std::collections::HashMap;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How long the whole question (name lookup and connection) may take.
const ASK_FOR: Duration = Duration::from_secs(2);
/// How long an answer is kept: a silent server briefly (F5 soon asks again), one that answered longer.
const KEEP_SILENT: Duration = Duration::from_secs(5);
const KEEP_ANSWERED: Duration = Duration::from_secs(60);
/// SMB, and NetBIOS session service for old servers.
const PORTS: [u16; 2] = [445, 139];

static SEEN: Mutex<Option<HashMap<String, (Instant, bool)>>> = Mutex::new(None);

/// The server of a UNC path (`\\server\share\...`, `\\?\UNC\server\share\...`) or of a network drive letter, when it is one to ask.
pub fn server_of(p: &Path) -> Option<String> {
    let s = p.to_string_lossy();
    let unc = if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        rest.to_string()
    } else if s.starts_with(r"\\?\") || s.starts_with(r"\\.\") {
        drive_target(s.get(4..)?)?
    } else if let Some(rest) = s.strip_prefix(r"\\") {
        rest.to_string()
    } else {
        drive_target(&s)?
    };
    let server = unc.split(['\\', '/']).next()?.to_string();
    worth_asking(&server).then_some(server)
}

fn worth_asking(server: &str) -> bool {
    let low = server.to_ascii_lowercase();
    !(low.is_empty()
        || low.contains('@')
        || matches!(low.as_str(), "wsl$" | "wsl.localhost" | "tsclient" | "localhost" | "127.0.0.1" | "::1" | "." | "?"))
}

/// `X:...` on a network drive: the `server\share` it is connected to (without the leading backslashes).
fn drive_target(s: &str) -> Option<String> {
    let b = s.as_bytes();
    if b.len() < 2 || b[1] != b':' || !b[0].is_ascii_alphabetic() {
        return None;
    }
    use windows::Win32::NetworkManagement::WNet::WNetGetConnectionW;
    use windows::core::PCWSTR;
    let local = crate::wide::wide(format!("{}:", b[0] as char));
    let mut buf = vec![0u16; 1024];
    let mut len = buf.len() as u32;
    // (only a share of the SMB redirector has a server to ask: a WinFsp, WebDAV or NFS drive is listed straight away)
    if !smb_drive(b[0] as char) {
        return None;
    }
    // (a local drive letter answers "not a network drive" without any network traffic)
    let r = unsafe { WNetGetConnectionW(PCWSTR(local.as_ptr()), Some(windows::core::PWSTR(buf.as_mut_ptr())), &mut len) };
    if r.0 != 0 {
        return None;
    }
    let remote = crate::wide::from_wide(&buf);
    remote.strip_prefix(r"\\").map(str::to_string)
}

/// Whether the drive letter is a share of Windows' SMB redirector (read from the object namespace: nothing goes over the network).
fn smb_drive(letter: char) -> bool {
    use windows::Win32::Storage::FileSystem::QueryDosDeviceW;
    use windows::core::PCWSTR;
    let name = crate::wide::wide(format!("{letter}:"));
    let mut buf = vec![0u16; 1024];
    let n = unsafe { QueryDosDeviceW(PCWSTR(name.as_ptr()), Some(&mut buf)) } as usize;
    // (not readable: asked as before, the lookup's own rule still protects a made-up name)
    n == 0 || smb_device(&crate::wide::from_wide(&buf[..n.min(buf.len())]))
}

/// Whether a drive letter's device (`\Device\LanmanRedirector\;Z:0000000000012345\nas\media`) is the SMB redirector's.
fn smb_device(target: &str) -> bool {
    target.to_ascii_lowercase().starts_with(r"\device\lanmanredirector")
}

/// Whether `server` answers on its SMB port within [`ASK_FOR`] (kept for a while, see [`KEEP_SILENT`]).
pub fn answers(server: &str) -> bool {
    answers_by(server, tcp)
}

/// One connection attempt: whether `addr` takes it within `limit`.
type Connect = fn(std::net::SocketAddr, Duration) -> bool;

fn tcp(addr: std::net::SocketAddr, limit: Duration) -> bool {
    TcpStream::connect_timeout(&addr, limit).is_ok()
}

/// [`answers`] with the connection attempt given: the tests stand in for a server that never answers, because no real address
/// is sure to stay silent (a VPN or proxy on a TUN adapter takes every connection itself, at once).
fn answers_by(server: &str, connect: Connect) -> bool {
    let key = server.to_ascii_lowercase();
    if let Some((at, ok)) = SEEN.lock().unwrap().as_ref().and_then(|m| m.get(&key).copied()) {
        if at.elapsed() < if ok { KEEP_ANSWERED } else { KEEP_SILENT } {
            return ok;
        }
    }
    let ok = ask(server, connect);
    SEEN.lock().unwrap().get_or_insert_with(HashMap::new).insert(key, (Instant::now(), ok));
    if !ok {
        log::info!("netprobe: {server} did not answer within {ASK_FOR:?}");
    }
    ok
}

/// The question itself, on a thread of its own so a name lookup that hangs cannot hold the caller past twice [`ASK_FOR`].
fn ask(server: &str, connect: Connect) -> bool {
    let (tx, rx) = std::sync::mpsc::channel();
    let host = server.to_string();
    // (set once the name is known to be a machine's: only then can "no answer in time" mean a silent server)
    let named = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let named_there = named.clone();
    std::thread::spawn(move || {
        let addrs: Vec<_> = match (host.as_str(), PORTS[0]).to_socket_addrs() {
            Ok(a) => a.collect(),
            // not a name this lookup knows: the listing goes ahead and Windows says what is wrong
            Err(_) => {
                let _ = tx.send(true);
                return;
            }
        };
        named_there.store(true, std::sync::atomic::Ordering::Relaxed);
        let candidates: Vec<std::net::SocketAddr> = PORTS
            .iter()
            .flat_map(|&port| addrs.iter().map(move |a| std::net::SocketAddr::new(a.ip(), port)))
            .collect();
        // The connection gets its own full budget, whatever the lookup above cost: a name without a DNS entry (a plain
        // workgroup computer, the common case for a mapped drive) resolves over NetBIOS or LLMNR broadcast, which alone can
        // take close to ASK_FOR; taking that out of the connection's own time left as little as nothing to answer in, so a
        // server that does answer, just not inside what was left, read as silent (reported as "accessible", #4897).
        let _ = tx.send(any_answers(candidates, ASK_FOR, connect));
    });
    // The limit passed. With the name still being looked up nothing is known about any server: Windows takes seconds to give up
    // on a name no machine has, and that is what a cloud drive's made-up server name is. The listing goes ahead. The wait here
    // covers a slow lookup (up to about ASK_FOR) and then the connection's own full ASK_FOR, so neither is shortchanged.
    rx.recv_timeout(ASK_FOR * 2 + Duration::from_millis(200)).unwrap_or_else(|_| !named.load(std::sync::atomic::Ordering::Relaxed))
}

/// Whether any of `candidates` takes a TCP connection within `limit`, all tried at once: an address that never answers (a link-local
/// IPv6 address the server does not listen on, given first by the name lookup) waits out its time without holding up the others
/// (issue 1361: tried one after another, the first took the whole limit and a server that answered on IPv4 read as silent).
fn any_answers(candidates: Vec<std::net::SocketAddr>, limit: Duration, connect: Connect) -> bool {
    if candidates.is_empty() || limit.is_zero() {
        return false;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let n = candidates.len();
    for a in candidates {
        let tx = tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(connect(a, limit));
        });
    }
    drop(tx);
    let until = Instant::now() + limit;
    for _ in 0..n {
        match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Ok(true) => return true,
            Ok(false) => {}
            Err(_) => return false,
        }
    }
    false
}

// ROUTER SHARES. One request can take a whole router down, internet included: a TP-Link router sharing the USB drive plugged into it
// stopped answering for about two minutes when an open and a query for the compressed size (SMB2 CREATE and QUERY_INFO,
// FileCompressionInformation, class 28) came in one compound message. Seen in three packet captures (2026-12-18 and 19), the last
// with a program that did only that. The same two sent one after the other, and compounds with other queries, it answers.
// GetCompressedFileSizeW asks it, a folder's size asks that of its first larger files (#2409), and Windows joins it with the open
// when it has just read the folder or the file's attributes. A program has no say in that, so the question is not asked of a
// router's share at all (`fileinfo::held_bytes`).
// Nothing says a server is a router, but a share whose server is this PC's default gateway is one in practice, and that is
// cheap to know: the gateways are in Windows' own table of adapters.

/// How long a server's router-or-not answer is kept (the gateway changes only with the network).
const KEEP_ROUTER: Duration = Duration::from_secs(300);

/// Per server: when it was asked, and whether it is a gateway of this PC.
static ROUTERS: Mutex<Option<HashMap<String, (Instant, bool)>>> = Mutex::new(None);

/// Whether `p` is on a share of this PC's router. May block for a name lookup: off the interface's thread.
pub fn on_router_share(p: &Path) -> bool {
    crate::localized::is_network(p) && server_of(p).is_some_and(|s| is_router(&s))
}

/// Whether `server` (a name or an address) is one of this PC's default gateways: in practice a home router sharing a USB drive.
/// Kept for [`KEEP_ROUTER`].
fn is_router(server: &str) -> bool {
    let key = server.to_ascii_lowercase();
    if let Some((at, router)) = ROUTERS.lock().unwrap().as_ref().and_then(|m| m.get(&key).copied())
        && at.elapsed() < KEEP_ROUTER
    {
        return router;
    }
    let addrs: Vec<std::net::IpAddr> = match server.parse::<std::net::IpAddr>() {
        Ok(ip) => vec![ip],
        // (the name was looked up a moment ago for the listing: Windows answers from its cache)
        Err(_) => (server, PORTS[0]).to_socket_addrs().map(|a| a.map(|s| s.ip()).collect()).unwrap_or_default(),
    };
    let router = !addrs.is_empty() && on_a_gateway(&addrs, &gateways());
    if router {
        log::info!("netprobe: {server} is this PC's gateway: compressed sizes are not asked of its share");
    }
    ROUTERS.lock().unwrap().get_or_insert_with(HashMap::new).insert(key, (Instant::now(), router));
    router
}

/// Whether any of a server's addresses is one of the gateways (an IPv4 address written as IPv6, `::ffff:192.168.0.1`, is the same).
fn on_a_gateway(addrs: &[std::net::IpAddr], gateways: &[std::net::IpAddr]) -> bool {
    addrs
        .iter()
        .map(|a| a.to_canonical())
        .filter(|a| !a.is_unspecified() && !a.is_loopback())
        .any(|a| gateways.iter().any(|g| g.to_canonical() == a))
}

/// The default gateways of this PC's adapters, from Windows' table of adapters (nothing goes over the network).
fn gateways() -> Vec<std::net::IpAddr> {
    use windows::Win32::NetworkManagement::IpHelper::{GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_MULTICAST, GetAdaptersAddresses, IP_ADAPTER_ADDRESSES_LH};
    let flags = GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST;
    // (the table's size is asked for, then the table; it can grow in between: a few tries, as in sysstatus' `route_of`)
    let mut size = 16 * 1024u32;
    let mut table: Vec<u64> = Vec::new();
    for _ in 0..4 {
        table = vec![0u64; (size as usize).div_ceil(8)];
        let code = unsafe { GetAdaptersAddresses(0, flags, None, Some(table.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH), &mut size) };
        match code {
            0 => break,
            // ERROR_BUFFER_OVERFLOW: `size` now says how much it wants
            111 => continue,
            _ => return Vec::new(),
        }
    }
    let mut out = Vec::new();
    // SAFETY: Windows filled `table` with a linked list that lies inside it; it is read while `table` lives
    unsafe {
        let mut at = table.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        while let Some(a) = at.as_ref() {
            at = a.Next;
            let mut g = a.FirstGatewayAddress;
            while let Some(gw) = g.as_ref() {
                out.extend(crate::sysstatus::network::ip_of(&gw.Address));
                g = gw.Next;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_on_a_gateway_is_a_router() {
        let ip = |s: &str| s.parse::<std::net::IpAddr>().unwrap();
        let gws = [ip("192.168.0.1"), ip("fe80::1")];
        assert!(on_a_gateway(&[ip("192.168.0.1")], &gws));
        // (a name that gave an IPv6 address first and the router's IPv4 one second)
        assert!(on_a_gateway(&[ip("fe80::2"), ip("192.168.0.1")], &gws));
        assert!(on_a_gateway(&[ip("::ffff:192.168.0.1")], &gws));
        // a NAS on the same network is not the router
        assert!(!on_a_gateway(&[ip("192.168.0.20")], &gws));
        assert!(!on_a_gateway(&[], &gws));
        assert!(!on_a_gateway(&[ip("192.168.0.1")], &[]));
        // (an adapter without a gateway can list 0.0.0.0: nothing is "on" it)
        assert!(!on_a_gateway(&[ip("0.0.0.0")], &[ip("0.0.0.0")]));
    }

    #[test]
    fn a_router_share_is_never_asked_for_a_files_compressed_size() {
        // (TEST-NET addresses, nobody there; one said to be the router by hand. Asked for real, Windows would look for it for seconds)
        ROUTERS.lock().unwrap().get_or_insert_with(HashMap::new).insert("192.0.2.80".into(), (Instant::now(), true));
        let f = Path::new(r"\\192.0.2.80\usb\music.zip");
        assert!(on_router_share(f));
        let asked = Instant::now();
        assert_eq!(crate::fileinfo::held_bytes(f), None);
        assert!(asked.elapsed() < Duration::from_secs(1), "the share was asked");
        assert!(!is_router("192.0.2.77"));
        assert!(!on_router_share(Path::new(r"C:\Windows\explorer.exe")));
    }

    #[test]
    fn servers_are_taken_from_unc_paths_and_redirectors_are_left_alone() {
        assert_eq!(server_of(Path::new(r"\\nas\media\films")), Some("nas".into()));
        assert_eq!(server_of(Path::new(r"\\?\UNC\192.168.1.20\share")), Some("192.168.1.20".into()));
        assert_eq!(server_of(Path::new(r"\\wsl$\Ubuntu\home")), None);
        assert_eq!(server_of(Path::new(r"\\wsl.localhost\Ubuntu")), None);
        assert_eq!(server_of(Path::new(r"\\tsclient\C")), None);
        assert_eq!(server_of(Path::new(r"\\files.example.com@SSL\DavWWWRoot")), None);
        assert_eq!(server_of(Path::new(r"\\localhost\c$")), None);
        assert_eq!(server_of(Path::new(r"\\?\C:\Windows")), None);
        assert_eq!(server_of(Path::new(r"C:\Windows")), None);
    }

    #[test]
    fn only_a_drive_of_the_smb_redirector_has_a_server_to_ask() {
        assert!(smb_device(r"\Device\LanmanRedirector\;Z:0000000000012345\nas\media"));
        assert!(!smb_device(r"\Device\WinFsp.Mup\;X:\Filen\Filen"));
        assert!(!smb_device(r"\Device\WebDavRedirector\;W:0000000000012345\files.example.com@SSL\DavWWWRoot"));
        assert!(!smb_device(r"\Device\HarddiskVolume3"));
        // this machine's system drive is a disk, not a share
        assert!(!smb_drive('C'));
    }

    /// A server that never answers: the attempt waits out its whole time. Stood in for rather than reached, because a VPN or
    /// proxy on a TUN adapter answers every address itself (a TEST-NET or unused private address connected in 1 to 25 ms here).
    fn silent(_: std::net::SocketAddr, limit: Duration) -> bool {
        std::thread::sleep(limit);
        false
    }

    /// The silent stand-in for 10.255.255.1, a real connection for everything else.
    fn silent_or_tcp(a: std::net::SocketAddr, limit: Duration) -> bool {
        if a.ip() == std::net::Ipv4Addr::new(10, 255, 255, 1) { silent(a, limit) } else { tcp(a, limit) }
    }

    /// Issue 1361: a server whose name gave an unreachable (link-local IPv6) address first and its IPv4 one second read as silent:
    /// the first try took the whole limit. Every address is tried at once, and any that answers is an answer.
    #[test]
    fn an_address_that_never_answers_does_not_hide_one_that_does() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        // (an address nobody answers: the connection waits until its time is up)
        let silent_addr: std::net::SocketAddr = format!("10.255.255.1:{port}").parse().unwrap();
        let open: std::net::SocketAddr = format!("127.0.0.1:{port}").parse().unwrap();
        let t = Instant::now();
        assert!(any_answers(vec![silent_addr, open], Duration::from_millis(1500), silent_or_tcp));
        assert!(t.elapsed() < Duration::from_millis(1000), "took {:?}", t.elapsed());
        drop(listener);
        assert!(!any_answers(vec![silent_addr], Duration::from_millis(300), silent_or_tcp));
    }

    #[test]
    fn a_name_no_machine_has_is_not_a_silent_server() {
        // (a cloud drive's made-up server name: Windows needs longer than the limit to give up on it, and the folder must be listed)
        let t = Instant::now();
        assert!(answers("rf-no-such-machine-zq7"));
        assert!(t.elapsed() < ASK_FOR + Duration::from_millis(800), "took {:?}", t.elapsed());
    }

    /// Issue 4897: the connection must not be charged for time the name lookup inside [`ask`] already spent; it gets the
    /// full [`ASK_FOR`] of its own, so a connection that only answers close to that limit still reads as answering. (A
    /// slow name lookup itself, as for a plain computer name resolved over NetBIOS rather than DNS, has no hook to stand
    /// in for here: only the connection step is pluggable. This covers the connection side of the fix end to end, through
    /// [`ask`] rather than [`any_answers`] alone, which already has its own tests above.)
    #[test]
    fn a_connection_close_to_the_limit_still_answers_through_ask() {
        let t = Instant::now();
        assert!(ask("192.0.2.1", |_, limit| {
            std::thread::sleep(limit.saturating_sub(Duration::from_millis(100)));
            true
        }));
        assert!(t.elapsed() < ASK_FOR + Duration::from_millis(500), "took {:?}", t.elapsed());
    }

    #[test]
    fn a_server_nobody_answers_is_told_within_the_limit() {
        // (a documentation address, TEST-NET-1, with the silent stand-in: see [`silent`])
        let t = Instant::now();
        assert!(!answers_by("192.0.2.1", silent));
        assert!(t.elapsed() < ASK_FOR + Duration::from_millis(500), "took {:?}", t.elapsed());
        // the answer is kept: asked again, it comes at once
        let t = Instant::now();
        assert!(!answers_by("192.0.2.1", silent));
        assert!(t.elapsed() < Duration::from_millis(50));
    }
}
