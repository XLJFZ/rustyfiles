//! Whether the server behind a network folder answers at all, asked quickly before the folder is read.
//!
//! A share on a server that is asleep, switched off or gone keeps a listing waiting for Windows' own SMB timeout: about 21 s here
//! (measured on 2026-11-23 against an address nobody answers), up to a minute elsewhere. A TCP connection to the server's SMB port
//! answers or not within a couple of seconds, so the folder says "the server does not answer" at once instead.
//!
//! Only plain servers are asked: `\\wsl$`, `\\wsl.localhost`, `\\tsclient` (redirectors, not TCP servers), WebDAV names
//! (`\\host@SSL\...`) and the local machine go straight to the listing. A name that does not resolve goes to the listing too: Windows
//! then gives its own error. A server reached only over SMB over QUIC (UDP) would read as silent; pressing F5 a few seconds later
//! asks again. A server can be serving the one connection it already has and refusing every further one (a router sharing a USB
//! disk, a report of 2026-12-27), so a connection this PC still holds to it ([`established`]) counts as an answer — but only with a
//! word from the host itself ([`answers_ping`]), for Windows keeps a row listed long after the other side is gone.
//!
//! A share can be served on a port of its own (`net use ... /TCPPORT:4450`, a phone's SMB server; issue 7661): nothing listens on the
//! usual ports there. Windows says nowhere which port a share is on, but the redirector's connection is in its table ([`redirector_to`]).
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

/// The addresses a server answered on, by its name. Looking the name up is the slow part for a computer without a DNS entry (2 to
/// 4 seconds), and with every answer kept for a minute a folder on a share waited that long again after each minute without use,
/// while Windows' own session to the server was alive all along (issue 7603). So these are asked first.
static KNOWN: Mutex<Option<HashMap<String, Vec<std::net::SocketAddr>>>> = Mutex::new(None);
/// How long a known address may take: a server on the same network answers in milliseconds, and one whose address changed must not
/// hold the full question up for long.
const ASK_KNOWN_FOR: Duration = Duration::from_millis(500);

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

/// What one connection attempt said: it `Took` the connection, the host `Refused` it (a word from the host itself: a dead host
/// cannot refuse, the stack says it only for a port that answered), or it stayed `Silent`.
enum Tried {
    Took,
    Refused,
    Silent,
}

/// One connection attempt: what `addr` said within `limit`.
type Connect = fn(std::net::SocketAddr, Duration) -> Tried;

/// How a connection attempt ended: taking it, a refusal from the host, or neither.
fn tried(r: std::io::Result<()>) -> Tried {
    match r {
        Ok(()) => Tried::Took,
        Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => Tried::Refused,
        Err(_) => Tried::Silent,
    }
}

fn tcp(addr: std::net::SocketAddr, limit: Duration) -> Tried {
    tried(TcpStream::connect_timeout(&addr, limit).map(|_| ()))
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
    let ok = known_answers(&key, connect) || ask(server, connect);
    SEEN.lock().unwrap().get_or_insert_with(HashMap::new).insert(key, (Instant::now(), ok));
    if !ok {
        log::info!("netprobe: {server} did not answer within {ASK_FOR:?}");
    }
    ok
}

/// Whether the server `key` takes a connection on an address it answered on before: no name lookup. False says nothing about the
/// server (its address may have changed), the full question follows then.
fn known_answers(key: &str, connect: Connect) -> bool {
    let known = KNOWN.lock().unwrap().as_ref().and_then(|m| m.get(key).cloned());
    known.is_some_and(|addrs| matches!(any_answers(addrs, ASK_KNOWN_FOR, connect), Tried::Took))
}

/// Every one of `ips` on every one of [`PORTS`].
fn on_ports(ips: &[std::net::IpAddr]) -> Vec<std::net::SocketAddr> {
    PORTS.iter().flat_map(|&port| ips.iter().map(move |&ip| std::net::SocketAddr::new(ip, port))).collect()
}

/// The question itself, on a thread of its own so a name lookup that hangs cannot hold the caller past three times [`ASK_FOR`].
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
        let ips: Vec<std::net::IpAddr> = addrs.iter().map(|a| a.ip()).collect();
        let v4s: Vec<std::net::Ipv4Addr> = addrs.iter().filter_map(|a| match a.ip() {
            std::net::IpAddr::V4(v4) => Some(v4),
            std::net::IpAddr::V6(_) => None,
        }).collect();
        // A share on a port of its own (issue 7661), while Windows is connected to it. The row alone is no answer here either: the
        // host has to take or refuse a connection on that port.
        if let Some(own) = redirector_to(&v4s, &tcp_rows()) {
            match connect(own, ASK_FOR) {
                Tried::Took => {
                    KNOWN.lock().unwrap().get_or_insert_with(HashMap::new).insert(host.to_ascii_lowercase(), vec![own]);
                    let _ = tx.send(true);
                    return;
                }
                Tried::Refused => {
                    let _ = tx.send(true);
                    return;
                }
                Tried::Silent => {}
            }
        }
        // The connection gets its own full budget, whatever the lookup above cost: a name without a DNS entry (a plain
        // workgroup computer, the common case for a mapped drive) resolves over NetBIOS or LLMNR broadcast, which alone can
        // take close to ASK_FOR; taking that out of the connection's own time left as little as nothing to answer in, so a
        // server that does answer, just not inside what was left, read as silent (reported as "accessible", #4897).
        let tried = any_answers(on_ports(&ips), ASK_FOR, connect);
        if matches!(tried, Tried::Took) {
            KNOWN.lock().unwrap().get_or_insert_with(HashMap::new).insert(host.to_ascii_lowercase(), on_ports(&ips));
        }
        // A server can be serving the one connection it already has and refusing every further one: a router sharing a USB disk
        // (a report of 2026-12-27: eleven mapped drives on one router, each reading "the server does not answer" while Explorer,
        // on the living session, opened them all). Such a server shows in Windows' table of connections, its session to this PC
        // still listed as established — but so does a server that is gone, for Windows keeps a row listed long after the other
        // side disappeared (a NAS switched off, a dropped VPN), and the row alone would hang the listing on Windows' own
        // timeout, the very thing this question is asked to avoid. So the row is an answer only with a word from the host itself:
        // a refusal of the connection just attempted, or an echo answered within the same budget.
        let _ = tx.send(match tried {
            Tried::Took => true,
            Tried::Refused => established(&v4s, &PORTS).is_some(),
            Tried::Silent => established(&v4s, &PORTS).is_some_and(|ip| answers_ping(ip, ASK_FOR)),
        });
    });
    // The limit passed. With the name still being looked up nothing is known about any server: Windows takes seconds to give up
    // on a name no machine has, and that is what a cloud drive's made-up server name is. The listing goes ahead. The wait here
    // covers a slow lookup (up to about ASK_FOR), the connection's own full ASK_FOR and an echo's, so none is shortchanged. (A share
    // on a port of its own that went silent takes one ASK_FOR more; the limit then says "silent", which is what it is.)
    rx.recv_timeout(ASK_FOR * 3 + Duration::from_millis(200)).unwrap_or_else(|_| !named.load(std::sync::atomic::Ordering::Relaxed))
}

/// The address this PC holds an established TCP connection to, when it is one of `ips` on one of `ports`: read from Windows' own
/// table of connections, nothing goes over the network. The redirector's session to a share's server is one, so a mapped drive or
/// a `\\server` folder being served right now has a server this PC is connected to. Only IPv4 is looked at here (`GetTcpTable`): a
/// server on IPv6 is left to the connection question alone.
fn established(ips: &[std::net::Ipv4Addr], ports: &[u16]) -> Option<std::net::Ipv4Addr> {
    use windows::Win32::NetworkManagement::IpHelper::{GetTcpTable, MIB_TCP_STATE_ESTAB, MIB_TCPTABLE};
    let mut size = 16 * 1024u32;
    let mut table: Vec<u64> = Vec::new();
    for _ in 0..4 {
        table = vec![0u64; (size as usize).div_ceil(8)];
        // SAFETY: `table` holds `size` bytes for Windows to fill
        let code = unsafe { GetTcpTable(Some(table.as_mut_ptr() as *mut MIB_TCPTABLE), &mut size, false) };
        match code {
            0 => break,
            // ERROR_INSUFFICIENT_BUFFER: `size` now says how much it wants
            122 => continue,
            _ => return None,
        }
    }
    // SAFETY: Windows wrote a row count and that many rows inside `table`, both read while it lives. The C struct ends in a row
    // array of one; the rows past the first lie in the rest of the allocation.
    unsafe {
        let t = &*(table.as_ptr() as *const MIB_TCPTABLE);
        for i in 0..t.dwNumEntries as usize {
            let r = &*t.table.as_ptr().add(i);
            // (dwRemoteAddr and the low half of dwRemotePort are in network byte order)
            let to = std::net::Ipv4Addr::from(u32::from_be(r.dwRemoteAddr));
            if r.Anonymous.dwState == MIB_TCP_STATE_ESTAB.0 as u32
                && ports.contains(&u16::from_be((r.dwRemotePort & 0xffff) as u16))
                && ips.contains(&to)
            {
                return Some(to);
            }
        }
    }
    None
}

/// One IPv4 connection of Windows' table that is established: its remote end, and the process that owns it.
struct TcpRow {
    to: std::net::SocketAddrV4,
    pid: u32,
}

/// The process id of Windows' kernel ("System"), which owns the SMB redirector's connections.
const SYSTEM: u32 = 4;

/// The connection the SMB redirector holds to one of `ips` on a port that is not one of [`PORTS`]. A program's own connection to the
/// same machine (its web page, open in a browser) is not the kernel's and says nothing about its shares.
fn redirector_to(ips: &[std::net::Ipv4Addr], rows: &[TcpRow]) -> Option<std::net::SocketAddr> {
    rows.iter().find(|r| r.pid == SYSTEM && ips.contains(r.to.ip()) && !PORTS.contains(&r.to.port())).map(|r| r.to.into())
}

/// The established IPv4 connections of this PC with their owners (`GetExtendedTcpTable`): read here, nothing goes over the network.
fn tcp_rows() -> Vec<TcpRow> {
    use windows::Win32::NetworkManagement::IpHelper::{GetExtendedTcpTable, MIB_TCP_STATE_ESTAB, MIB_TCPTABLE_OWNER_PID, TCP_TABLE_OWNER_PID_CONNECTIONS};
    use windows::Win32::Networking::WinSock::AF_INET;
    let mut size = 32 * 1024u32;
    let mut table: Vec<u64> = Vec::new();
    let mut read = false;
    for _ in 0..4 {
        table = vec![0u64; (size as usize).div_ceil(8)];
        // SAFETY: `table` holds `size` bytes for Windows to fill
        let code = unsafe { GetExtendedTcpTable(Some(table.as_mut_ptr() as *mut _), &mut size, false, AF_INET.0 as u32, TCP_TABLE_OWNER_PID_CONNECTIONS, 0) };
        match code {
            0 => {
                read = true;
                break;
            }
            // ERROR_INSUFFICIENT_BUFFER: `size` now says how much it wants
            122 => continue,
            _ => break,
        }
    }
    if !read {
        return Vec::new();
    }
    // SAFETY: Windows wrote a row count and that many rows inside `table`, both read while it lives
    unsafe {
        let t = &*(table.as_ptr() as *const MIB_TCPTABLE_OWNER_PID);
        (0..t.dwNumEntries as usize)
            .map(|i| &*t.table.as_ptr().add(i))
            .filter(|r| r.dwState == MIB_TCP_STATE_ESTAB.0 as u32)
            .map(|r| TcpRow {
                // (the address and the low half of the port are in network byte order)
                to: std::net::SocketAddrV4::new(u32::from_be(r.dwRemoteAddr).into(), u16::from_be((r.dwRemotePort & 0xffff) as u16)),
                pid: r.dwOwningPid,
            })
            .collect()
    }
}

/// Whether `ip` answers an ICMP echo within `wait` (`IcmpSendEcho`): a word from the host itself, asked of a server whose
/// session this PC still holds after the connection question came back without one. A host that is gone sends nothing, and a
/// reply with a status other than success — a router saying "destination unreachable" — is not the host's own word. Three echoes
/// are asked, each given a third of `wait`: as `ping` asks its four, for a link can lose a single echo (the router of the report
/// answered in about 40 ms on a link whose new connections wait out whole seconds, and there one lost echo read a drive that was
/// being served as "the server does not answer", 2026-12-28).
fn answers_ping(ip: std::net::Ipv4Addr, wait: Duration) -> bool {
    use windows::Win32::NetworkManagement::IpHelper::{IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho, ICMP_ECHO_REPLY, IP_SUCCESS};
    let Ok(h) = (unsafe { IcmpCreateFile() }) else { return false };
    // (an echo with data in it, and room for the answer's record, its data and the error of an unroutable address)
    let asked = b"rustyfiles";
    let size = std::mem::size_of::<ICMP_ECHO_REPLY>() + asked.len() + 64;
    let mut reply = vec![0u64; size.div_ceil(8)];
    // (the wait of one echo is also the pause before the next: a reply comes back long before its time is up, or not at all)
    let one = u32::try_from(wait.as_millis().div_ceil(3)).unwrap_or(u32::MAX);
    let answered = (0..3).any(|_| {
        // SAFETY: the handle is the one just made, the reply has room for the echo sent (the destination is in network byte order)
        let n = unsafe {
            IcmpSendEcho(
                h,
                u32::from_le_bytes(ip.octets()),
                asked.as_ptr() as *const _,
                asked.len() as u16,
                None,
                reply.as_mut_ptr() as *mut _,
                size as u32,
                one,
            )
        };
        // SAFETY: `reply` holds the record Windows wrote for the echo just sent (nothing is read without its reply)
        n > 0 && (unsafe { (*(reply.as_ptr() as *const ICMP_ECHO_REPLY)).Status }) == IP_SUCCESS
    });
    // SAFETY: the one question this handle was made for is asked and read
    unsafe {
        let _ = IcmpCloseHandle(h);
    }
    answered
}

/// The best word of `candidates` within `limit`, all tried at once: an address that never answers (a link-local
/// IPv6 address the server does not listen on, given first by the name lookup) waits out its time without holding up the others
/// (issue 1361: tried one after another, the first took the whole limit and a server that answered on IPv4 read as silent).
fn any_answers(candidates: Vec<std::net::SocketAddr>, limit: Duration, connect: Connect) -> Tried {
    if candidates.is_empty() || limit.is_zero() {
        return Tried::Silent;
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
    let mut best = Tried::Silent;
    for _ in 0..n {
        match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Ok(Tried::Took) => return Tried::Took,
            // (a refusal from one address is still a word from the host)
            Ok(Tried::Refused) => best = Tried::Refused,
            Ok(Tried::Silent) => {}
            Err(_) => return best,
        }
    }
    best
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
    fn silent(_: std::net::SocketAddr, limit: Duration) -> Tried {
        std::thread::sleep(limit);
        Tried::Silent
    }

    /// The silent stand-in for 10.255.255.1, a real connection for everything else.
    fn silent_or_tcp(a: std::net::SocketAddr, limit: Duration) -> Tried {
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
        assert!(matches!(any_answers(vec![silent_addr, open], Duration::from_millis(1500), silent_or_tcp), Tried::Took));
        assert!(t.elapsed() < Duration::from_millis(1000), "took {:?}", t.elapsed());
        drop(listener);
        assert!(!matches!(any_answers(vec![silent_addr], Duration::from_millis(300), silent_or_tcp), Tried::Took));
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
            Tried::Took
        }));
        assert!(t.elapsed() < ASK_FOR + Duration::from_millis(500), "took {:?}", t.elapsed());
    }

    /// A server this PC is already connected to has a row in the table: a real connection to a listener on this machine stands in
    /// for the redirector's SMB session to a share's server. A port only listened on is not an answer — only a connection's
    /// remote end is one.
    #[test]
    fn a_server_this_pc_is_connected_to_has_a_row_in_the_table() {
        let listener = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        assert!(established(&[std::net::Ipv4Addr::LOCALHOST], &[port]).is_none(), "a listener alone is no answer");
        let client = std::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)).unwrap();
        let _served = listener.accept().unwrap();
        assert!(established(&[std::net::Ipv4Addr::LOCALHOST], &[port]).is_some(), "an established connection is an answer");
        drop(client);
        drop(_served);
    }

    /// Issue 7661: a phone serving a share on port 4450 was never listed, since only the usual ports were asked.
    #[test]
    fn a_share_on_a_port_of_its_own_is_found_by_the_redirectors_connection() {
        let phone = std::net::Ipv4Addr::new(192, 168, 100, 20);
        let row = |ip, port, pid| TcpRow { to: std::net::SocketAddrV4::new(ip, port), pid };
        assert_eq!(redirector_to(&[phone], &[row(phone, 4450, SYSTEM)]), Some("192.168.100.20:4450".parse().unwrap()));
        // a browser on the same machine's web page, another machine's share, and a share on the usual port
        assert!(redirector_to(&[phone], &[row(phone, 8080, 1234)]).is_none());
        assert!(redirector_to(&[phone], &[row(std::net::Ipv4Addr::new(192, 168, 100, 21), 4450, SYSTEM)]).is_none());
        assert!(redirector_to(&[phone], &[row(phone, 445, SYSTEM)]).is_none());
    }

    #[test]
    fn windows_table_names_the_owner_of_a_connection() {
        let listener = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let _client = std::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)).unwrap();
        let _served = listener.accept().unwrap();
        assert!(tcp_rows().iter().any(|r| r.to.port() == port && r.to.ip().is_loopback() && r.pid == std::process::id()));
    }

    /// How a connection attempt ended is told apart, the refusal standing on its own: a dead host cannot refuse, so a refusal is
    /// a word from a live one with no room for another connection.
    #[test]
    fn a_refusal_is_told_from_a_taken_connection_and_a_silent_one() {
        assert!(matches!(tried(Ok(())), Tried::Took));
        assert!(matches!(tried(Err(std::io::Error::from(std::io::ErrorKind::ConnectionRefused))), Tried::Refused));
        for kind in [std::io::ErrorKind::TimedOut, std::io::ErrorKind::HostUnreachable, std::io::ErrorKind::ConnectionAborted] {
            assert!(matches!(tried(Err(std::io::Error::from(kind))), Tried::Silent), "{kind:?}");
        }
    }

    /// A host that is there answers an echo: this machine answers on loopback, as the router of the report answered in 44 ms while
    /// its one connection was being served.
    #[test]
    fn a_host_that_is_there_answers_an_echo() {
        assert!(answers_ping(std::net::Ipv4Addr::LOCALHOST, Duration::from_secs(2)));
    }

    /// Issue 7603: once a server has answered, asking it again after a while does not wait for its name to be looked up again.
    #[test]
    fn a_server_that_answered_before_is_asked_without_a_name_lookup() {
        fn takes(_: std::net::SocketAddr, _: Duration) -> Tried {
            Tried::Took
        }
        // (an address given as the name needs no lookup: the full question remembers it)
        assert!(ask("192.0.2.3", takes));
        assert_eq!(KNOWN.lock().unwrap().as_ref().and_then(|m| m.get("192.0.2.3").cloned()), Some(on_ports(&["192.0.2.3".parse().unwrap()])));
        // (a name nothing resolves: Windows takes seconds over it, so an answer at once came from the remembered address)
        KNOWN.lock().unwrap().get_or_insert_with(HashMap::new).insert("rf-known-zq8".into(), on_ports(&["192.0.2.4".parse().unwrap()]));
        let t = Instant::now();
        assert!(answers_by("RF-Known-zq8", takes));
        assert!(t.elapsed() < Duration::from_millis(300), "took {:?}", t.elapsed());
        // an address that went silent decides nothing, and does not hold the full question up for its whole time
        let t = Instant::now();
        assert!(!known_answers("rf-known-zq8", silent));
        assert!(t.elapsed() < ASK_KNOWN_FOR + Duration::from_millis(300), "took {:?}", t.elapsed());
        assert!(!known_answers("rf-never-asked-zq8", takes));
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
