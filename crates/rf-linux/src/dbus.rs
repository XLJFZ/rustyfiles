//! Minimal D-Bus session bus wire client for Linux desktop integrations (zero extra dependencies).
//!
//! Used for freedesktop `org.freedesktop.FileManager1` ("Show in folder", #5412) and
//! `com.canonical.Unity.LauncherEntry` (taskbar progress, #1362). All I/O runs on dedicated
//! background threads so nothing blocks the UI thread.

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, RawFd};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::Duration;

const MSG_METHOD_CALL: u8 = 1;
const MSG_METHOD_RETURN: u8 = 2;
const MSG_ERROR: u8 = 3;
const MSG_SIGNAL: u8 = 4;

const HDR_PATH: u8 = 1;
const HDR_INTERFACE: u8 = 2;
const HDR_MEMBER: u8 = 3;
const HDR_ERROR_NAME: u8 = 4;
const HDR_REPLY_SERIAL: u8 = 5;
const HDR_DESTINATION: u8 = 6;
const HDR_SENDER: u8 = 7;
const HDR_SIGNATURE: u8 = 8;

const FLAG_NO_REPLY_EXPECTED: u8 = 0x01;

const MAX_HEADER_BYTES: usize = 1 << 20;
const MAX_BODY_BYTES: usize = 16 << 20;

/// Parsed session bus endpoint from `DBUS_SESSION_BUS_ADDRESS` or `$XDG_RUNTIME_DIR/bus`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BusAddress {
    Path(PathBuf),
    Abstract(Vec<u8>),
}

pub(crate) fn parse_bus_address(raw: &str) -> Option<BusAddress> {
    for entry in raw.split(';') {
        let Some(params) = entry.trim().strip_prefix("unix:") else { continue };
        for kv in params.split(',') {
            if let Some(val) = kv.strip_prefix("path=") {
                let bytes = unescape_addr(val)?;
                if !bytes.is_empty() && !bytes.contains(&0) {
                    use std::os::unix::ffi::OsStringExt;
                    return Some(BusAddress::Path(PathBuf::from(std::ffi::OsString::from_vec(bytes))));
                }
            } else if let Some(val) = kv.strip_prefix("abstract=") {
                let bytes = unescape_addr(val)?;
                if !bytes.is_empty() {
                    return Some(BusAddress::Abstract(bytes));
                }
            }
        }
    }
    None
}

fn unescape_addr(s: &str) -> Option<Vec<u8>> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hi = hex_nibble(*b.get(i + 1)?)?;
            let lo = hex_nibble(*b.get(i + 2)?)?;
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    Some(out)
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn session_bus_address() -> Option<BusAddress> {
    if let Ok(addr) = std::env::var("DBUS_SESSION_BUS_ADDRESS")
        && let Some(parsed) = parse_bus_address(&addr)
    {
        return Some(parsed);
    }
    let dir = std::env::var_os("XDG_RUNTIME_DIR")?;
    let path = PathBuf::from(dir).join("bus");
    path.exists().then_some(BusAddress::Path(path))
}

fn connect_address(addr: &BusAddress) -> io::Result<UnixStream> {
    match addr {
        BusAddress::Path(p) => UnixStream::connect(p),
        BusAddress::Abstract(name) => {
            let sa = SocketAddr::from_abstract_name(name)?;
            UnixStream::connect_addr(&sa)
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// D-Bus wire encoding (little-endian v1)
// ---------------------------------------------------------------------------------------------------------------------

#[derive(Default)]
pub(crate) struct Writer {
    buf: Vec<u8>,
}

impl Writer {
    pub(crate) fn new() -> Self {
        Self { buf: Vec::with_capacity(128) }
    }

    pub(crate) fn pad(&mut self, align: usize) {
        let rem = self.buf.len() % align;
        if rem != 0 {
            self.buf.resize(self.buf.len() + (align - rem), 0);
        }
    }

    pub(crate) fn u8(&mut self, v: u8) {
        self.buf.push(v);
    }

    pub(crate) fn u32(&mut self, v: u32) {
        self.pad(4);
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    pub(crate) fn f64(&mut self, v: f64) {
        self.pad(8);
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    pub(crate) fn string(&mut self, s: &str) {
        self.u32(s.len() as u32);
        self.buf.extend_from_slice(s.as_bytes());
        self.buf.push(0);
    }

    pub(crate) fn signature(&mut self, s: &str) {
        self.u8(s.len() as u8);
        self.buf.extend_from_slice(s.as_bytes());
        self.buf.push(0);
    }

    /// Writes an array whose element alignment is `elem_align`, filling in the byte length automatically.
    pub(crate) fn array(&mut self, elem_align: usize, f: impl FnOnce(&mut Self)) {
        self.pad(4);
        let len_pos = self.buf.len();
        self.buf.extend_from_slice(&0u32.to_le_bytes());
        self.pad(elem_align);
        let start = self.buf.len();
        f(self);
        let byte_len = (self.buf.len() - start) as u32;
        self.buf[len_pos..len_pos + 4].copy_from_slice(&byte_len.to_le_bytes());
    }

    pub(crate) fn into_bytes(self) -> Vec<u8> {
        self.buf
    }
}

pub(crate) enum HeaderField<'a> {
    Path(&'a str),
    Interface(&'a str),
    Member(&'a str),
    ErrorName(&'a str),
    ReplySerial(u32),
    Destination(&'a str),
    Signature(&'a str),
}

pub(crate) fn encode_message(msg_type: u8, flags: u8, serial: u32, fields: &[HeaderField<'_>], body: &[u8]) -> Vec<u8> {
    let mut w = Writer::new();
    w.u8(b'l');
    w.u8(msg_type);
    w.u8(flags);
    w.u8(1);
    w.u32(body.len() as u32);
    w.u32(serial);
    w.array(8, |w| {
        for field in fields {
            w.pad(8);
            match field {
                HeaderField::Path(s) => {
                    w.u8(HDR_PATH);
                    w.signature("o");
                    w.string(s);
                }
                HeaderField::Interface(s) => {
                    w.u8(HDR_INTERFACE);
                    w.signature("s");
                    w.string(s);
                }
                HeaderField::Member(s) => {
                    w.u8(HDR_MEMBER);
                    w.signature("s");
                    w.string(s);
                }
                HeaderField::ErrorName(s) => {
                    w.u8(HDR_ERROR_NAME);
                    w.signature("s");
                    w.string(s);
                }
                HeaderField::ReplySerial(n) => {
                    w.u8(HDR_REPLY_SERIAL);
                    w.signature("u");
                    w.u32(*n);
                }
                HeaderField::Destination(s) => {
                    w.u8(HDR_DESTINATION);
                    w.signature("s");
                    w.string(s);
                }
                HeaderField::Signature(s) => {
                    w.u8(HDR_SIGNATURE);
                    w.signature("g");
                    w.signature(s);
                }
            }
        }
    });
    w.pad(8);
    let mut bytes = w.into_bytes();
    bytes.extend_from_slice(body);
    bytes
}

// ---------------------------------------------------------------------------------------------------------------------
// D-Bus wire decoding
// ---------------------------------------------------------------------------------------------------------------------

pub(crate) struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
    le: bool,
}

impl<'a> Reader<'a> {
    pub(crate) fn new(buf: &'a [u8], le: bool) -> Self {
        Self { buf, pos: 0, le }
    }

    pub(crate) fn pad(&mut self, align: usize) -> Option<()> {
        let rem = self.pos % align;
        if rem != 0 {
            let next = self.pos.checked_add(align - rem)?;
            if next > self.buf.len() {
                return None;
            }
            self.pos = next;
        }
        Some(())
    }

    pub(crate) fn u8(&mut self) -> Option<u8> {
        let v = *self.buf.get(self.pos)?;
        self.pos += 1;
        Some(v)
    }

    pub(crate) fn u32(&mut self) -> Option<u32> {
        self.pad(4)?;
        let bytes: [u8; 4] = self.buf.get(self.pos..self.pos + 4)?.try_into().ok()?;
        self.pos += 4;
        Some(if self.le { u32::from_le_bytes(bytes) } else { u32::from_be_bytes(bytes) })
    }

    pub(crate) fn string(&mut self) -> Option<&'a str> {
        let len = self.u32()? as usize;
        let end = self.pos.checked_add(len)?;
        let s = std::str::from_utf8(self.buf.get(self.pos..end)?).ok()?;
        // Trailing NUL byte required by the D-Bus wire spec.
        if *self.buf.get(end)? != 0 {
            return None;
        }
        self.pos = end + 1;
        Some(s)
    }

    pub(crate) fn signature(&mut self) -> Option<&'a str> {
        let len = self.u8()? as usize;
        let end = self.pos.checked_add(len)?;
        let s = std::str::from_utf8(self.buf.get(self.pos..end)?).ok()?;
        if *self.buf.get(end)? != 0 {
            return None;
        }
        self.pos = end + 1;
        Some(s)
    }

    pub(crate) fn string_array(&mut self) -> Option<Vec<String>> {
        let byte_len = self.u32()? as usize;
        self.pad(4)?;
        let end = self.pos.checked_add(byte_len)?;
        if end > self.buf.len() {
            return None;
        }
        let mut out = Vec::new();
        while self.pos < end {
            out.push(self.string()?.to_string());
        }
        (self.pos == end).then_some(out)
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Message {
    pub msg_type: u8,
    pub flags: u8,
    pub serial: u32,
    pub le: bool,
    pub path: Option<String>,
    pub interface: Option<String>,
    pub member: Option<String>,
    pub sender: Option<String>,
    pub reply_serial: Option<u32>,
    #[cfg(test)]
    pub signature: Option<String>,
    pub body: Vec<u8>,
}

pub(crate) fn read_message(r: &mut impl Read) -> io::Result<Message> {
    let mut fixed = [0u8; 16];
    r.read_exact(&mut fixed)?;
    let le = match fixed[0] {
        b'l' => true,
        b'B' => false,
        _ => return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid D-Bus endianness")),
    };
    let msg_type = fixed[1];
    let flags = fixed[2];
    if fixed[3] != 1 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "unsupported D-Bus protocol version"));
    }
    let read_u32 = |b: [u8; 4]| if le { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) };
    let body_len = read_u32([fixed[4], fixed[5], fixed[6], fixed[7]]) as usize;
    let serial = read_u32([fixed[8], fixed[9], fixed[10], fixed[11]]);
    let fields_len = read_u32([fixed[12], fixed[13], fixed[14], fixed[15]]) as usize;
    if fields_len > MAX_HEADER_BYTES || body_len > MAX_BODY_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "D-Bus message exceeds size limit"));
    }
    let header_unpadded = 16 + fields_len;
    let header_pad = (8 - (header_unpadded % 8)) % 8;
    let mut fields_and_pad = vec![0u8; fields_len + header_pad];
    r.read_exact(&mut fields_and_pad)?;
    let mut body = vec![0u8; body_len];
    r.read_exact(&mut body)?;

    let mut path = None;
    let mut interface = None;
    let mut member = None;
    let mut sender = None;
    let mut reply_serial = None;
    #[cfg(test)]
    let mut signature = None;

    // Header field positions start at offset 16 (already 8-byte aligned), so relative offsets align identically.
    let mut hr = Reader::new(&fields_and_pad[..fields_len], le);
    while hr.pos < fields_len {
        let Some(()) = hr.pad(8) else { break };
        if hr.pos >= fields_len {
            break;
        }
        let Some(code) = hr.u8() else { break };
        let Some(sig) = hr.signature() else { break };
        match (code, sig) {
            (HDR_PATH, "o") => path = hr.string().map(str::to_string),
            (HDR_INTERFACE, "s") => interface = hr.string().map(str::to_string),
            (HDR_MEMBER, "s") => member = hr.string().map(str::to_string),
            (HDR_SENDER, "s") => sender = hr.string().map(str::to_string),
            (HDR_REPLY_SERIAL, "u") => reply_serial = hr.u32(),
            #[cfg(test)]
            (HDR_SIGNATURE, "g") => signature = hr.signature().map(str::to_string),
            // Skip any other standard header field (`ERROR_NAME`, `DESTINATION`, `UNIX_FDS`, ...).
            (_, "s" | "o") => {
                if hr.string().is_none() {
                    break;
                }
            }
            (_, "g") => {
                if hr.signature().is_none() {
                    break;
                }
            }
            (_, "u") => {
                if hr.u32().is_none() {
                    break;
                }
            }
            (_, "y") => {
                if hr.u8().is_none() {
                    break;
                }
            }
            _ => break,
        }
    }

    Ok(Message {
        msg_type,
        flags,
        serial,
        le,
        path,
        interface,
        member,
        sender,
        reply_serial,
        #[cfg(test)]
        signature,
        body,
    })
}

// ---------------------------------------------------------------------------------------------------------------------
// Session bus connection + SASL EXTERNAL handshake
// ---------------------------------------------------------------------------------------------------------------------

pub(crate) struct SessionBus {
    pub(crate) stream: UnixStream,
    next_serial: u32,
    pub(crate) pending: VecDeque<Message>,
}

impl SessionBus {
    pub(crate) fn connect() -> io::Result<Self> {
        let addr = session_bus_address().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no D-Bus session bus address"))?;
        let stream = connect_address(&addr)?;
        Self::handshake(stream)
    }

    pub(crate) fn handshake(mut stream: UnixStream) -> io::Result<Self> {
        let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));
        let uid = unsafe { libc::getuid() }.to_string();
        let uid_hex: String = uid.bytes().map(|b| format!("{b:02x}")).collect();
        let auth = format!("\0AUTH EXTERNAL {uid_hex}\r\n");
        stream.write_all(auth.as_bytes())?;
        stream.flush()?;

        let line = read_crlf_line(&mut stream)?;
        if !line.starts_with("OK ") {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, format!("D-Bus auth failed: {line}")));
        }
        stream.write_all(b"BEGIN\r\n")?;
        stream.flush()?;

        let mut bus = Self { stream, next_serial: 1, pending: VecDeque::new() };
        let hello_serial = bus.send_call("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "Hello", None, &[])?;
        bus.wait_reply(hello_serial)?;
        Ok(bus)
    }

    pub(crate) fn next_serial(&mut self) -> u32 {
        let s = self.next_serial;
        self.next_serial = self.next_serial.wrapping_add(1).max(1);
        s
    }

    pub(crate) fn send_call(
        &mut self,
        dest: &str,
        path: &str,
        iface: &str,
        member: &str,
        sig: Option<&str>,
        body: &[u8],
    ) -> io::Result<u32> {
        let serial = self.next_serial();
        let mut fields = vec![
            HeaderField::Path(path),
            HeaderField::Interface(iface),
            HeaderField::Member(member),
            HeaderField::Destination(dest),
        ];
        if let Some(s) = sig {
            fields.push(HeaderField::Signature(s));
        }
        let msg = encode_message(MSG_METHOD_CALL, 0, serial, &fields, body);
        self.stream.write_all(&msg)?;
        self.stream.flush()?;
        Ok(serial)
    }

    pub(crate) fn send_signal(&mut self, path: &str, iface: &str, member: &str, sig: &str, body: &[u8]) -> io::Result<()> {
        let serial = self.next_serial();
        let fields = [
            HeaderField::Path(path),
            HeaderField::Interface(iface),
            HeaderField::Member(member),
            HeaderField::Signature(sig),
        ];
        let msg = encode_message(MSG_SIGNAL, FLAG_NO_REPLY_EXPECTED, serial, &fields, body);
        self.stream.write_all(&msg)?;
        self.stream.flush()
    }

    pub(crate) fn send_reply(&mut self, reply_serial: u32, dest: Option<&str>, sig: Option<&str>, body: &[u8]) -> io::Result<()> {
        let serial = self.next_serial();
        let mut fields = vec![HeaderField::ReplySerial(reply_serial)];
        if let Some(d) = dest {
            fields.push(HeaderField::Destination(d));
        }
        if let Some(s) = sig {
            fields.push(HeaderField::Signature(s));
        }
        let msg = encode_message(MSG_METHOD_RETURN, FLAG_NO_REPLY_EXPECTED, serial, &fields, body);
        self.stream.write_all(&msg)?;
        self.stream.flush()
    }

    pub(crate) fn send_error(&mut self, reply_serial: u32, dest: Option<&str>, error_name: &str, text: &str) -> io::Result<()> {
        let serial = self.next_serial();
        let mut fields = vec![HeaderField::ErrorName(error_name), HeaderField::ReplySerial(reply_serial)];
        if let Some(d) = dest {
            fields.push(HeaderField::Destination(d));
        }
        fields.push(HeaderField::Signature("s"));
        let mut bw = Writer::new();
        bw.string(text);
        let msg = encode_message(MSG_ERROR, FLAG_NO_REPLY_EXPECTED, serial, &fields, &bw.into_bytes());
        self.stream.write_all(&msg)?;
        self.stream.flush()
    }

    pub(crate) fn request_name(&mut self, name: &str, flags: u32) -> io::Result<u32> {
        let mut bw = Writer::new();
        bw.string(name);
        bw.u32(flags);
        let serial = self.send_call("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "RequestName", Some("su"), &bw.into_bytes())?;
        let reply = self.wait_reply(serial)?;
        let mut r = Reader::new(&reply.body, reply.le);
        r.u32().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid RequestName reply"))
    }

    pub(crate) fn release_name(&mut self, name: &str) -> io::Result<()> {
        let mut bw = Writer::new();
        bw.string(name);
        let serial = self.send_call("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "ReleaseName", Some("s"), &bw.into_bytes())?;
        let _ = self.wait_reply(serial)?;
        Ok(())
    }

    pub(crate) fn wait_reply(&mut self, serial: u32) -> io::Result<Message> {
        loop {
            let msg = read_message(&mut self.stream)?;
            if msg.reply_serial == Some(serial) {
                if msg.msg_type == MSG_ERROR {
                    return Err(io::Error::other("D-Bus method call returned an error"));
                }
                return Ok(msg);
            }
            // Keep any method calls that arrive during D-Bus activation before RequestName's reply.
            if msg.msg_type == MSG_METHOD_CALL {
                self.pending.push_back(msg);
            }
        }
    }
}

fn read_crlf_line(r: &mut impl Read) -> io::Result<String> {
    let mut out = Vec::with_capacity(64);
    let mut byte = [0u8; 1];
    while out.len() < 4096 {
        r.read_exact(&mut byte)?;
        out.push(byte[0]);
        if out.ends_with(b"\r\n") {
            out.truncate(out.len() - 2);
            return String::from_utf8(out).map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "non-UTF8 SASL reply"));
        }
    }
    Err(io::Error::new(io::ErrorKind::InvalidData, "SASL line too long"))
}

// ---------------------------------------------------------------------------------------------------------------------
// org.freedesktop.FileManager1 ("Show in folder" from browsers and other apps, #5412)
// ---------------------------------------------------------------------------------------------------------------------

pub mod filemanager1 {
    use super::*;

    pub const BUS_NAME: &str = "org.freedesktop.FileManager1";
    pub const OBJECT_PATH: &str = "/org/freedesktop/FileManager1";
    pub const SERVICE_FILE: &str = "org.rustyfiles.FileManager1.service";

    const NAME_FLAG_ALLOW_REPLACEMENT: u32 = 0x1;
    const NAME_FLAG_REPLACE_EXISTING: u32 = 0x2;
    const NAME_FLAG_DO_NOT_QUEUE: u32 = 0x4;

    const INTROSPECT_XML: &str = concat!(
        "<!DOCTYPE node PUBLIC \"-//freedesktop//DTD D-BUS Object Introspection 1.0//EN\"\n",
        " \"http://www.freedesktop.org/standards/dbus/1.0/introspect.dtd\">\n",
        "<node name=\"/org/freedesktop/FileManager1\">\n",
        "  <interface name=\"org.freedesktop.FileManager1\">\n",
        "    <method name=\"ShowFolders\">\n",
        "      <arg type=\"as\" name=\"URIs\" direction=\"in\"/>\n",
        "      <arg type=\"s\" name=\"StartupId\" direction=\"in\"/>\n",
        "    </method>\n",
        "    <method name=\"ShowItems\">\n",
        "      <arg type=\"as\" name=\"URIs\" direction=\"in\"/>\n",
        "      <arg type=\"s\" name=\"StartupId\" direction=\"in\"/>\n",
        "    </method>\n",
        "    <method name=\"ShowItemProperties\">\n",
        "      <arg type=\"as\" name=\"URIs\" direction=\"in\"/>\n",
        "      <arg type=\"s\" name=\"StartupId\" direction=\"in\"/>\n",
        "    </method>\n",
        "  </interface>\n",
        "  <interface name=\"org.freedesktop.DBus.Peer\">\n",
        "    <method name=\"Ping\"/>\n",
        "    <method name=\"GetMachineId\">\n",
        "      <arg type=\"s\" name=\"machine_uuid\" direction=\"out\"/>\n",
        "    </method>\n",
        "  </interface>\n",
        "  <interface name=\"org.freedesktop.DBus.Introspectable\">\n",
        "    <method name=\"Introspect\">\n",
        "      <arg type=\"s\" name=\"xml_data\" direction=\"out\"/>\n",
        "    </method>\n",
        "  </interface>\n",
        "</node>\n",
    );

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum Request {
        ShowItems(Vec<PathBuf>),
        ShowFolders(Vec<PathBuf>),
        ShowItemProperties(Vec<PathBuf>),
    }

    type Handler = Arc<dyn Fn(Request) + Send + Sync>;

    struct Control {
        handler: Option<Handler>,
        wanted: bool,
        running: bool,
        wake_wr: Option<RawFd>,
    }

    static CONTROL: OnceLock<Mutex<Control>> = OnceLock::new();

    fn control() -> &'static Mutex<Control> {
        CONTROL.get_or_init(|| Mutex::new(Control { handler: None, wanted: false, running: false, wake_wr: None }))
    }

    /// D-Bus activation service file installed in `$XDG_DATA_HOME/dbus-1/services/` when rustyfiles
    /// is chosen as the default file manager (#5412).
    pub fn service_text(exe: &str) -> String {
        let cmd = if exe.bytes().any(|b| b.is_ascii_whitespace() || matches!(b, b'"' | b'\'' | b'\\')) {
            let escaped = exe.replace('\\', "\\\\").replace('"', "\\\"");
            format!("\"{escaped}\" --no-window")
        } else {
            format!("{exe} --no-window")
        };
        format!("[D-BUS Service]\nName={BUS_NAME}\nExec={cmd}\n")
    }

    fn service_path() -> Option<PathBuf> {
        dirs::data_dir().map(|d| d.join("dbus-1").join("services").join(SERVICE_FILE))
    }

    pub fn install_service(exe: &str) -> io::Result<()> {
        let Some(path) = service_path() else { return Ok(()) };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, service_text(exe))
    }

    pub fn remove_service() {
        if let Some(path) = service_path() {
            let _ = std::fs::remove_file(path);
        }
    }

    /// Whether this process should own `org.freedesktop.FileManager1` on the session bus:
    /// only when rustyfiles is currently the default file manager (or explicitly requested for
    /// testing), so Dolphin/Nautilus/Nemo stay undisturbed otherwise (#5412).
    ///
    /// Reads `mimeapps.list` directly instead of spawning `xdg-mime` so startup stays off the disk/shell.
    pub fn should_serve() -> bool {
        if std::env::var_os("RUSTYFILES_DBUS_FILEMANAGER1").is_some() {
            return true;
        }
        is_current_default()
    }

    fn is_current_default() -> bool {
        default_dir_handler_in_config().as_deref().is_some_and(is_our_entry)
    }

    /// The desktop ids rustyfiles may be the default file manager under: the per-user entry it
    /// writes itself, and the one the `.deb`, `.rpm` and AppImage packages install. A desktop's
    /// own "Default applications" page and `xdg-mime default rustyfiles.desktop inode/directory`
    /// write the packaged id, which must count as ours too (issue 5412).
    pub(crate) fn is_our_entry(id: &str) -> bool {
        id == crate::default_fm::DESKTOP_ID || id == super::taskbar_progress::PACKAGE_DESKTOP_ID
    }

    fn default_dir_handler_in_config() -> Option<String> {
        let desktops = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
        let sys_cfg = crate::openwith::xdg_list("XDG_CONFIG_DIRS", "/etc/xdg");
        let sys_data = crate::openwith::xdg_list("XDG_DATA_DIRS", "/usr/local/share:/usr/share");
        default_dir_handler_in(
            dirs::config_dir().as_deref(),
            dirs::data_dir().as_deref(),
            &desktops,
            &sys_cfg,
            &sys_data,
        )
    }

    pub(crate) fn default_dir_handler_in(
        cfg_dir: Option<&Path>,
        data_dir: Option<&Path>,
        desktops_env: &str,
        sys_cfg_dirs: &str,
        sys_data_dirs: &str,
    ) -> Option<String> {
        let desktops: Vec<String> = desktops_env
            .split(':')
            .filter(|s| !s.is_empty())
            .map(|s| s.to_ascii_lowercase())
            .collect();
        let mut files = Vec::with_capacity(8);
        let push_dir = |files: &mut Vec<PathBuf>, dir: PathBuf| {
            for d in &desktops {
                files.push(dir.join(format!("{d}-mimeapps.list")));
            }
            files.push(dir.join("mimeapps.list"));
        };
        if let Some(cfg) = cfg_dir {
            push_dir(&mut files, cfg.to_path_buf());
        }
        for dir in sys_cfg_dirs.split(':').filter(|s| !s.is_empty()) {
            push_dir(&mut files, PathBuf::from(dir));
        }
        if let Some(data) = data_dir {
            push_dir(&mut files, data.join("applications"));
        }
        for dir in sys_data_dirs.split(':').filter(|s| !s.is_empty()) {
            push_dir(&mut files, PathBuf::from(dir).join("applications"));
        }
        for file in files {
            let Ok(text) = std::fs::read_to_string(file) else { continue };
            if let Some(first) = parse_default_dir_handler(&text) {
                return Some(first);
            }
        }
        None
    }

    pub(crate) fn reconcile_service(forced: bool, is_default: bool, service_file: Option<&Path>) -> bool {
        if forced {
            return true;
        }
        if is_default {
            return true;
        }
        // User picked another default file manager outside RustyFiles (e.g. KDE/GNOME settings):
        // remove our user-level D-Bus service file so it stops shadowing the system one (#5412).
        if let Some(path) = service_file {
            let _ = std::fs::remove_file(path);
        }
        false
    }

    pub(crate) fn parse_default_dir_handler(text: &str) -> Option<String> {
        let mut in_default = false;
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with('[') && trimmed.ends_with(']') {
                in_default = trimmed == "[Default Applications]";
                continue;
            }
            if in_default
                && let Some(val) = trimmed.strip_prefix("inode/directory=")
                && let Some(first) = val.split(';').map(str::trim).find(|s| !s.is_empty())
            {
                return Some(first.to_string());
            }
        }
        None
    }

    /// Registers the callback that acts on incoming `FileManager1` requests and starts the D-Bus
    /// listener immediately when rustyfiles is the default file manager. Removes any stale
    /// user-level `.service` file when another file manager is now the default.
    pub fn start(handler: impl Fn(Request) + Send + Sync + 'static) {
        let handler: Handler = Arc::new(handler);
        let forced = std::env::var_os("RUSTYFILES_DBUS_FILEMANAGER1").is_some();
        let is_default = !forced && is_current_default();
        let serve_now = reconcile_service(forced, is_default, service_path().as_deref());
        let mut st = control().lock().unwrap_or_else(|e| e.into_inner());
        st.handler = Some(handler);
        st.wanted = serve_now;
        if serve_now && !st.running {
            spawn_locked(&mut st);
        }
    }

    /// Claims or releases `org.freedesktop.FileManager1` live when the user toggles "Default file manager".
    pub fn sync_registration(enabled: bool) {
        let mut st = control().lock().unwrap_or_else(|e| e.into_inner());
        st.wanted = enabled;
        if enabled {
            if !st.running && st.handler.is_some() {
                spawn_locked(&mut st);
            }
        } else if let Some(fd) = st.wake_wr {
            let byte = [1u8];
            unsafe {
                let _ = libc::write(fd, byte.as_ptr().cast(), 1);
            }
        }
    }

    fn spawn_locked(st: &mut Control) {
        let Some(handler) = st.handler.clone() else { return };
        let mut fds = [-1 as libc::c_int; 2];
        if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC | libc::O_NONBLOCK) } != 0 {
            return;
        }
        let (wake_rd, wake_wr) = (fds[0], fds[1]);
        st.running = true;
        st.wake_wr = Some(wake_wr);
        let spawned = std::thread::Builder::new().name("rf-filemanager1".into()).spawn(move || {
            serve_thread(handler, wake_rd);
            let mut st = control().lock().unwrap_or_else(|e| e.into_inner());
            st.running = false;
            if st.wake_wr == Some(wake_wr) {
                st.wake_wr = None;
            }
            unsafe {
                libc::close(wake_rd);
                libc::close(wake_wr);
            }
        });
        if spawned.is_err() {
            st.running = false;
            st.wake_wr = None;
            unsafe {
                libc::close(wake_rd);
                libc::close(wake_wr);
            }
        }
    }

    fn serve_thread(handler: Handler, wake_rd: RawFd) {
        let mut bus = match SessionBus::connect() {
            Ok(b) => b,
            Err(e) => {
                log::debug!("filemanager1: session bus unavailable ({e})");
                return;
            }
        };
        let flags = NAME_FLAG_ALLOW_REPLACEMENT | NAME_FLAG_REPLACE_EXISTING | NAME_FLAG_DO_NOT_QUEUE;
        match bus.request_name(BUS_NAME, flags) {
            // 1 = PRIMARY_OWNER, 4 = ALREADY_OWNER
            Ok(1 | 4) => log::info!("filemanager1: serving {BUS_NAME}"),
            Ok(code) => {
                log::info!("filemanager1: could not claim {BUS_NAME} (reply={code})");
                return;
            }
            Err(e) => {
                log::debug!("filemanager1: RequestName failed ({e})");
                return;
            }
        }
        // Process any method calls queued during D-Bus activation before RequestName finished.
        while let Some(msg) = bus.pending.pop_front() {
            if !handle_message(&mut bus, &msg, &*handler) {
                return;
            }
        }
        let bus_fd = bus.stream.as_raw_fd();
        loop {
            let mut pfds = [
                libc::pollfd { fd: bus_fd, events: libc::POLLIN, revents: 0 },
                libc::pollfd { fd: wake_rd, events: libc::POLLIN, revents: 0 },
            ];
            let rc = unsafe { libc::poll(pfds.as_mut_ptr(), 2, -1) };
            if rc < 0 {
                if io::Error::last_os_error().raw_os_error() == Some(libc::EINTR) {
                    continue;
                }
                break;
            }
            if pfds[1].revents != 0 {
                let mut drain = [0u8; 32];
                unsafe {
                    while libc::read(wake_rd, drain.as_mut_ptr().cast(), drain.len()) > 0 {}
                }
                let wanted = control().lock().unwrap_or_else(|e| e.into_inner()).wanted;
                if !wanted {
                    let _ = bus.release_name(BUS_NAME);
                    log::info!("filemanager1: released {BUS_NAME}");
                    break;
                }
            }
            if pfds[0].revents != 0 {
                let msg = match read_message(&mut bus.stream) {
                    Ok(m) => m,
                    Err(_) => break,
                };
                if !handle_message(&mut bus, &msg, &*handler) {
                    break;
                }
            }
        }
    }

    /// Processes one incoming D-Bus message. Returns `false` if we lost ownership of the bus name.
    pub(crate) fn handle_message(bus: &mut SessionBus, msg: &Message, handler: &dyn Fn(Request)) -> bool {
        if msg.msg_type == MSG_SIGNAL
            && msg.interface.as_deref() == Some("org.freedesktop.DBus")
            && msg.member.as_deref() == Some("NameLost")
        {
            let mut r = Reader::new(&msg.body, msg.le);
            if r.string() == Some(BUS_NAME) {
                log::info!("filemanager1: lost {BUS_NAME}");
                return false;
            }
            return true;
        }
        if msg.msg_type != MSG_METHOD_CALL {
            return true;
        }
        let needs_reply = msg.flags & FLAG_NO_REPLY_EXPECTED == 0;
        let dest = msg.sender.as_deref();
        let path = msg.path.as_deref().unwrap_or("");
        let iface = msg.interface.as_deref();
        let member = msg.member.as_deref().unwrap_or("");
        match (iface, member) {
            (Some("org.freedesktop.FileManager1") | None, "ShowItems" | "ShowFolders" | "ShowItemProperties") if path == OBJECT_PATH => {
                let Some(uris) = decode_uris_arg(&msg.body, msg.le) else {
                    if needs_reply {
                        let _ = bus.send_error(msg.serial, dest, "org.freedesktop.DBus.Error.InvalidArgs", "expected (as, s)");
                    }
                    return true;
                };
                if needs_reply {
                    let _ = bus.send_reply(msg.serial, dest, None, &[]);
                }
                let paths = decode_local_paths(&uris);
                if !paths.is_empty() {
                    let req = match member {
                        "ShowItems" => Request::ShowItems(paths),
                        "ShowFolders" => Request::ShowFolders(paths),
                        _ => Request::ShowItemProperties(paths),
                    };
                    handler(req);
                }
            }
            (Some("org.freedesktop.DBus.Peer") | None, "Ping") => {
                if needs_reply {
                    let _ = bus.send_reply(msg.serial, dest, None, &[]);
                }
            }
            (Some("org.freedesktop.DBus.Peer") | None, "GetMachineId") => {
                if needs_reply {
                    let id = std::fs::read_to_string("/etc/machine-id")
                        .or_else(|_| std::fs::read_to_string("/var/lib/dbus/machine-id"))
                        .map(|s| s.trim().to_string())
                        .unwrap_or_default();
                    let mut bw = Writer::new();
                    bw.string(&id);
                    let _ = bus.send_reply(msg.serial, dest, Some("s"), &bw.into_bytes());
                }
            }
            (Some("org.freedesktop.DBus.Introspectable") | None, "Introspect") => {
                if needs_reply {
                    let xml = match path {
                        "/" => "<node><node name=\"org\"/></node>",
                        "/org" => "<node><node name=\"freedesktop\"/></node>",
                        "/org/freedesktop" => "<node><node name=\"FileManager1\"/></node>",
                        OBJECT_PATH => INTROSPECT_XML,
                        _ => "<node/>",
                    };
                    let mut bw = Writer::new();
                    bw.string(xml);
                    let _ = bus.send_reply(msg.serial, dest, Some("s"), &bw.into_bytes());
                }
            }
            _ => {
                if needs_reply {
                    let _ = bus.send_error(
                        msg.serial,
                        dest,
                        "org.freedesktop.DBus.Error.UnknownMethod",
                        &format!("unknown method {member}"),
                    );
                }
            }
        }
        true
    }

    pub(crate) fn decode_uris_arg(body: &[u8], le: bool) -> Option<Vec<String>> {
        let mut r = Reader::new(body, le);
        r.string_array()
    }

    pub(crate) fn decode_local_paths(uris: &[String]) -> Vec<PathBuf> {
        uris.iter().filter_map(|u| decode_local_uri(u)).collect()
    }

    fn decode_local_uri(uri: &str) -> Option<PathBuf> {
        if uri.contains('\0') {
            return None;
        }
        if let Some(p) = crate::recent::file_uri_path(uri) {
            return (!p.as_os_str().as_encoded_bytes().contains(&0)).then_some(p);
        }
        let p = Path::new(uri);
        p.is_absolute().then(|| p.to_path_buf())
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Taskbar progress over com.canonical.Unity.LauncherEntry.Update (KDE Plasma, GNOME Dock, Plank)
// ---------------------------------------------------------------------------------------------------------------------

pub mod taskbar_progress {
    use super::*;

    const OBJECT_PATH: &str = "/com/rustyfiles/linux";
    const INTERFACE: &str = "com.canonical.Unity.LauncherEntry";
    const MEMBER: &str = "Update";
    /// Desktop entry installed by the `.deb`, `.rpm`, and AppImage packages (`packaging/linux/rustyfiles.desktop`).
    pub(crate) const PACKAGE_DESKTOP_ID: &str = "rustyfiles.desktop";

    #[derive(Debug, Clone, Copy, PartialEq)]
    pub enum State {
        None,
        Busy,
        Normal(f32),
        Paused(f32),
        Error(f32),
    }

    struct Pending {
        state: Option<State>,
    }

    static STARTED: AtomicBool = AtomicBool::new(false);
    static QUEUE: OnceLock<(Mutex<Pending>, Condvar)> = OnceLock::new();

    /// Reports the running file operations' progress to the Linux desktop taskbar/dock (#1362).
    ///
    /// Lazily connects on a background thread only after the first active operation so startup
    /// pays zero threads, sockets or D-Bus round-trips while idle.
    pub fn set(_hwnd: isize, state: State) {
        if state == State::None && !STARTED.load(Ordering::Acquire) {
            return;
        }
        let q = QUEUE.get_or_init(|| (Mutex::new(Pending { state: None }), Condvar::new()));
        {
            let mut lock = q.0.lock().unwrap_or_else(|e| e.into_inner());
            lock.state = Some(state);
        }
        if !STARTED.swap(true, Ordering::AcqRel) {
            let _ = std::thread::Builder::new().name("rf-taskbar-dbus".into()).spawn(worker_loop);
        }
        q.1.notify_one();
    }

    fn worker_loop() {
        let Some(q) = QUEUE.get() else { return };
        let app_uri = format!("application://{}", desktop_id());
        let mut bus: Option<SessionBus> = None;
        loop {
            let state = {
                let mut lock = q.0.lock().unwrap_or_else(|e| e.into_inner());
                while lock.state.is_none() {
                    lock = q.1.wait(lock).unwrap_or_else(|e| e.into_inner());
                }
                lock.state.take().unwrap()
            };
            if bus.is_none() {
                match SessionBus::connect() {
                    Ok(conn) => bus = Some(conn),
                    Err(e) => {
                        log::debug!("taskbar_progress: session bus unavailable ({e})");
                        continue;
                    }
                }
            }
            let body = encode_unity_update(&app_uri, state);
            if let Some(conn) = bus.as_mut()
                && conn.send_signal(OBJECT_PATH, INTERFACE, MEMBER, "sa{sv}", &body).is_err()
            {
                // Drop broken connection so the next update retries once cleanly.
                bus = None;
            }
        }
    }

    fn desktop_filename(raw: &str) -> Option<String> {
        let name = Path::new(raw).file_name()?.to_str()?;
        (name.len() > ".desktop".len() && name.ends_with(".desktop") && !name.contains('\0')).then(|| name.to_string())
    }

    /// Picks the `.desktop` entry ID matching this installation so Plasma, GNOME Dock and Plank
    /// attach progress to the running window's launcher item:
    /// 1. The entry that launched this exact process (`GIO_LAUNCHED_DESKTOP_FILE` with matching PID,
    ///    or `BAMF_DESKTOP_FILE_HINT` naming rustyfiles), which also covers AppImage integrations.
    /// 2. The packaged `.deb`/`.rpm`/AppImage entry (`rustyfiles.desktop`) when installed.
    /// 3. The per-user entry (`com.rustyfiles.linux.desktop`) written for local/source builds.
    /// 4. Fallback to `rustyfiles.desktop`.
    pub(crate) fn desktop_id_in(
        launched_desktop_file: Option<&str>,
        launched_pid: Option<u32>,
        current_pid: u32,
        bamf_hint: Option<&str>,
        xdg_data_dirs: &[PathBuf],
    ) -> String {
        if launched_pid == Some(current_pid)
            && let Some(id) = launched_desktop_file.and_then(desktop_filename)
        {
            return id;
        }
        if let Some(id) = bamf_hint
            .and_then(desktop_filename)
            .filter(|id| id.to_ascii_lowercase().contains("rustyfiles"))
        {
            return id;
        }
        if xdg_data_dirs.iter().any(|d| d.join("applications").join(PACKAGE_DESKTOP_ID).is_file()) {
            return PACKAGE_DESKTOP_ID.to_string();
        }
        if xdg_data_dirs.iter().any(|d| d.join("applications").join(crate::default_fm::DESKTOP_ID).is_file()) {
            return crate::default_fm::DESKTOP_ID.to_string();
        }
        PACKAGE_DESKTOP_ID.to_string()
    }

    fn desktop_id() -> String {
        let launched = std::env::var("GIO_LAUNCHED_DESKTOP_FILE").ok();
        let launched_pid = std::env::var("GIO_LAUNCHED_DESKTOP_FILE_PID").ok().and_then(|s| s.parse().ok());
        let bamf = std::env::var("BAMF_DESKTOP_FILE_HINT").ok();
        let mut data_dirs = Vec::new();
        if let Some(home) = dirs::data_dir() {
            data_dirs.push(home);
        }
        let sys = crate::openwith::xdg_list("XDG_DATA_DIRS", "/usr/local/share:/usr/share");
        data_dirs.extend(sys.split(':').filter(|s| !s.is_empty()).map(PathBuf::from));
        desktop_id_in(launched.as_deref(), launched_pid, std::process::id(), bamf.as_deref(), &data_dirs)
    }

    pub(crate) fn encode_unity_update(app_uri: &str, state: State) -> Vec<u8> {
        let (visible, progress, urgent) = match state {
            State::None => (false, None, false),
            State::Busy => (true, Some(0.0), false),
            State::Normal(v) | State::Paused(v) => (true, Some(f64::from(v.clamp(0.0, 1.0))), false),
            State::Error(v) => (true, Some(f64::from(v.clamp(0.0, 1.0))), true),
        };
        let mut w = Writer::new();
        w.string(app_uri);
        w.array(8, |w| {
            write_dict_bool(w, "progress-visible", visible);
            if let Some(p) = progress {
                write_dict_f64(w, "progress", p);
            }
            write_dict_bool(w, "urgent", urgent);
        });
        w.into_bytes()
    }

    fn write_dict_bool(w: &mut Writer, key: &str, val: bool) {
        w.pad(8);
        w.string(key);
        w.signature("b");
        w.u32(u32::from(val));
    }

    fn write_dict_f64(w: &mut Writer, key: &str, val: f64) {
        w.pad(8);
        w.string(key);
        w.signature("d");
        w.f64(val);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_unix_path_and_abstract_bus_addresses() {
        assert_eq!(
            parse_bus_address("unix:path=/run/user/1000/bus"),
            Some(BusAddress::Path(PathBuf::from("/run/user/1000/bus")))
        );
        assert_eq!(
            parse_bus_address("unix:path=/tmp/my%20bus,guid=abcd"),
            Some(BusAddress::Path(PathBuf::from("/tmp/my bus")))
        );
        assert_eq!(
            parse_bus_address("tcp:host=127.0.0.1;unix:abstract=/tmp/dbus-abc,guid=1234"),
            Some(BusAddress::Abstract(b"/tmp/dbus-abc".to_vec()))
        );
        assert_eq!(parse_bus_address("unix:path=/tmp/bad%00bus"), None);
        assert_eq!(parse_bus_address("tcp:host=127.0.0.1"), None);
    }

    #[test]
    fn filemanager1_dispatches_show_items_folders_and_properties() {
        let (client, mut server) = UnixStream::pair().unwrap();
        let server_thread = std::thread::spawn(move || {
            let mut nul = [0u8; 1];
            server.read_exact(&mut nul).unwrap();
            let _ = read_crlf_line(&mut server).unwrap();
            server.write_all(b"OK 0123456789abcdef0123456789abcdef\r\n").unwrap();
            let _ = read_crlf_line(&mut server).unwrap();
            let hello = read_message(&mut server).unwrap();
            let mut bw = Writer::new();
            bw.string(":1.50");
            server
                .write_all(&encode_message(
                    MSG_METHOD_RETURN,
                    0,
                    1,
                    &[HeaderField::ReplySerial(hello.serial), HeaderField::Signature("s")],
                    &bw.into_bytes(),
                ))
                .unwrap();

            // Send ShowItems, ShowFolders, ShowItemProperties, and Introspect calls to the client.
            let send_fm = |s: &mut UnixStream, serial: u32, member: &str, uris: &[&str]| {
                let mut b = Writer::new();
                b.array(4, |w| {
                    for u in uris {
                        w.string(u);
                    }
                });
                b.string("");
                s.write_all(&encode_message(
                    MSG_METHOD_CALL,
                    0,
                    serial,
                    &[
                        HeaderField::Path(filemanager1::OBJECT_PATH),
                        HeaderField::Interface(filemanager1::BUS_NAME),
                        HeaderField::Member(member),
                        HeaderField::Signature("ass"),
                    ],
                    &b.into_bytes(),
                ))
                .unwrap();
            };

            send_fm(&mut server, 10, "ShowItems", &["file:///tmp/my%20doc.pdf", "https://ignored.example/x"]);
            let r1 = read_message(&mut server).unwrap();
            assert_eq!(r1.msg_type, MSG_METHOD_RETURN);
            assert_eq!(r1.reply_serial, Some(10));

            send_fm(&mut server, 11, "ShowFolders", &["file://localhost/tmp/dir"]);
            let r2 = read_message(&mut server).unwrap();
            assert_eq!(r2.msg_type, MSG_METHOD_RETURN);
            assert_eq!(r2.reply_serial, Some(11));

            send_fm(&mut server, 12, "ShowItemProperties", &["/tmp/direct.txt"]);
            let r3 = read_message(&mut server).unwrap();
            assert_eq!(r3.msg_type, MSG_METHOD_RETURN);
            assert_eq!(r3.reply_serial, Some(12));

            server
                .write_all(&encode_message(
                    MSG_METHOD_CALL,
                    0,
                    13,
                    &[
                        HeaderField::Path(filemanager1::OBJECT_PATH),
                        HeaderField::Interface("org.freedesktop.DBus.Introspectable"),
                        HeaderField::Member("Introspect"),
                    ],
                    &[],
                ))
                .unwrap();
            let r4 = read_message(&mut server).unwrap();
            assert_eq!(r4.msg_type, MSG_METHOD_RETURN);
            assert_eq!(r4.reply_serial, Some(13));
            let mut r = Reader::new(&r4.body, r4.le);
            assert!(r.string().unwrap().contains("org.freedesktop.FileManager1"));
        });

        let mut bus = SessionBus::handshake(client).unwrap();
        let seen = Mutex::new(Vec::new());
        for _ in 0..4 {
            let msg = read_message(&mut bus.stream).unwrap();
            assert!(filemanager1::handle_message(&mut bus, &msg, &|req| {
                seen.lock().unwrap().push(req);
            }));
        }
        server_thread.join().unwrap();
        let seen = seen.into_inner().unwrap();
        assert_eq!(
            seen,
            vec![
                filemanager1::Request::ShowItems(vec![PathBuf::from("/tmp/my doc.pdf")]),
                filemanager1::Request::ShowFolders(vec![PathBuf::from("/tmp/dir")]),
                filemanager1::Request::ShowItemProperties(vec![PathBuf::from("/tmp/direct.txt")]),
            ]
        );
    }

    #[test]
    fn filemanager1_service_file_quotes_only_when_needed() {
        assert_eq!(
            filemanager1::service_text("/usr/bin/rustyfiles"),
            "[D-BUS Service]\nName=org.freedesktop.FileManager1\nExec=/usr/bin/rustyfiles --no-window\n"
        );
        assert_eq!(
            filemanager1::service_text("/home/u/My Apps/rustyfiles.AppImage"),
            "[D-BUS Service]\nName=org.freedesktop.FileManager1\nExec=\"/home/u/My Apps/rustyfiles.AppImage\" --no-window\n"
        );
        let mimeapps = "[Added Associations]\ninode/directory=other.desktop;\n[Default Applications]\ninode/directory=com.rustyfiles.linux.desktop;org.kde.dolphin.desktop;\n";
        assert_eq!(filemanager1::parse_default_dir_handler(mimeapps).as_deref(), Some("com.rustyfiles.linux.desktop"));
        assert_eq!(filemanager1::parse_default_dir_handler("[Added Associations]\ninode/directory=com.rustyfiles.linux.desktop;\n"), None);
    }

    /// Issue 5412: a packaged rustyfiles is the default under `rustyfiles.desktop`, a build from
    /// the source tree under `com.rustyfiles.linux.desktop`; both must count, or the running app
    /// leaves "Show in folder" unanswered in the first case.
    #[test]
    fn filemanager1_counts_the_packaged_and_the_per_user_entry_as_ours() {
        assert!(filemanager1::is_our_entry("rustyfiles.desktop"));
        assert!(filemanager1::is_our_entry(crate::default_fm::DESKTOP_ID));
        assert!(!filemanager1::is_our_entry("org.kde.dolphin.desktop"));
        assert!(!filemanager1::is_our_entry(""));
    }

    #[test]
    fn filemanager1_drops_stale_service_file_when_another_fm_is_default() {
        let dir = std::env::temp_dir().join(format!("rf-fm1-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cfg = dir.join("config");
        let data = dir.join("data");
        std::fs::create_dir_all(&cfg).unwrap();
        let service = data.join("dbus-1/services/org.rustyfiles.FileManager1.service");
        std::fs::create_dir_all(service.parent().unwrap()).unwrap();
        std::fs::write(&service, filemanager1::service_text("/usr/bin/rustyfiles")).unwrap();

        // While RustyFiles is the default, serving stays active and the service file remains.
        std::fs::write(cfg.join("mimeapps.list"), "[Default Applications]\ninode/directory=com.rustyfiles.linux.desktop;\n").unwrap();
        let is_default = filemanager1::default_dir_handler_in(Some(&cfg), Some(&data), "KDE", "", "").as_deref()
            == Some(crate::default_fm::DESKTOP_ID);
        assert!(filemanager1::reconcile_service(false, is_default, Some(&service)));
        assert!(service.exists());

        // Switching back to Dolphin in system settings leaves the old service file behind;
        // reconcile_service must decline to serve and remove the stale user-level service file.
        std::fs::write(cfg.join("mimeapps.list"), "[Default Applications]\ninode/directory=org.kde.dolphin.desktop;\n").unwrap();
        let is_default = filemanager1::default_dir_handler_in(Some(&cfg), Some(&data), "KDE", "", "").as_deref()
            == Some(crate::default_fm::DESKTOP_ID);
        assert!(!is_default);
        assert!(!filemanager1::reconcile_service(false, is_default, Some(&service)));
        assert!(!service.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unity_update_encoding_matches_dbus_wire_layout() {
        let body = taskbar_progress::encode_unity_update(
            "application://rustyfiles.desktop",
            taskbar_progress::State::Normal(0.5),
        );
        let raw = encode_message(
            MSG_SIGNAL,
            FLAG_NO_REPLY_EXPECTED,
            7,
            &[
                HeaderField::Path("/com/rustyfiles/linux"),
                HeaderField::Interface("com.canonical.Unity.LauncherEntry"),
                HeaderField::Member("Update"),
                HeaderField::Signature("sa{sv}"),
            ],
            &body,
        );
        let msg = read_message(&mut raw.as_slice()).unwrap();
        assert_eq!(msg.msg_type, MSG_SIGNAL);
        assert_eq!(msg.serial, 7);
        assert_eq!(msg.interface.as_deref(), Some("com.canonical.Unity.LauncherEntry"));
        assert_eq!(msg.member.as_deref(), Some("Update"));
        assert_eq!(msg.signature.as_deref(), Some("sa{sv}"));

        // Verify the body's sa{sv} encoding byte-by-byte: app_uri, dict array length, 3 entries.
        let mut r = Reader::new(&msg.body, true);
        assert_eq!(r.string(), Some("application://rustyfiles.desktop"));
        let dict_len = r.u32().unwrap() as usize;
        r.pad(8).unwrap();
        let dict_end = r.pos + dict_len;
        assert_eq!(dict_end, msg.body.len());

        r.pad(8).unwrap();
        assert_eq!(r.string(), Some("progress-visible"));
        assert_eq!(r.signature(), Some("b"));
        assert_eq!(r.u32(), Some(1));

        r.pad(8).unwrap();
        assert_eq!(r.string(), Some("progress"));
        assert_eq!(r.signature(), Some("d"));
        r.pad(8).unwrap();
        let prog = f64::from_le_bytes(msg.body[r.pos..r.pos + 8].try_into().unwrap());
        assert!((prog - 0.5).abs() < 1e-12);
        r.pos += 8;

        r.pad(8).unwrap();
        assert_eq!(r.string(), Some("urgent"));
        assert_eq!(r.signature(), Some("b"));
        assert_eq!(r.u32(), Some(0));
        assert_eq!(r.pos, dict_end);
    }

    #[test]
    fn unity_none_hides_progress_and_error_sets_urgent() {
        let none_body = taskbar_progress::encode_unity_update("application://x.desktop", taskbar_progress::State::None);
        let mut r = Reader::new(&none_body, true);
        assert_eq!(r.string(), Some("application://x.desktop"));
        let len = r.u32().unwrap() as usize;
        r.pad(8).unwrap();
        let end = r.pos + len;
        r.pad(8).unwrap();
        assert_eq!(r.string(), Some("progress-visible"));
        assert_eq!(r.signature(), Some("b"));
        assert_eq!(r.u32(), Some(0));
        r.pad(8).unwrap();
        assert_eq!(r.string(), Some("urgent"));
        assert_eq!(r.signature(), Some("b"));
        assert_eq!(r.u32(), Some(0));
        assert_eq!(r.pos, end);

        let err_body = taskbar_progress::encode_unity_update("application://x.desktop", taskbar_progress::State::Error(1.5));
        let mut r = Reader::new(&err_body, true);
        assert_eq!(r.string(), Some("application://x.desktop"));
        let _ = r.u32().unwrap();
        r.pad(8).unwrap();
        r.pad(8).unwrap();
        assert_eq!(r.string(), Some("progress-visible"));
        assert_eq!(r.signature(), Some("b"));
        assert_eq!(r.u32(), Some(1));
        r.pad(8).unwrap();
        assert_eq!(r.string(), Some("progress"));
        assert_eq!(r.signature(), Some("d"));
        r.pad(8).unwrap();
        let prog = f64::from_le_bytes(err_body[r.pos..r.pos + 8].try_into().unwrap());
        assert!((prog - 1.0).abs() < 1e-12, "clamped to 1.0");
        r.pos += 8;
        r.pad(8).unwrap();
        assert_eq!(r.string(), Some("urgent"));
        assert_eq!(r.signature(), Some("b"));
        assert_eq!(r.u32(), Some(1));
    }

    #[test]
    fn handshake_and_signal_round_trip_over_unix_socket() {
        let (client, mut server) = UnixStream::pair().unwrap();
        let server_thread = std::thread::spawn(move || {
            let mut nul = [0u8; 1];
            server.read_exact(&mut nul).unwrap();
            assert_eq!(nul[0], 0);
            let auth = read_crlf_line(&mut server).unwrap();
            assert!(auth.starts_with("AUTH EXTERNAL "));
            server.write_all(b"OK 0123456789abcdef0123456789abcdef\r\n").unwrap();
            let begin = read_crlf_line(&mut server).unwrap();
            assert_eq!(begin, "BEGIN");
            let hello = read_message(&mut server).unwrap();
            assert_eq!(hello.member.as_deref(), Some("Hello"));
            let mut bw = Writer::new();
            bw.string(":1.99");
            let reply = encode_message(
                MSG_METHOD_RETURN,
                0,
                1,
                &[HeaderField::ReplySerial(hello.serial), HeaderField::Signature("s")],
                &bw.into_bytes(),
            );
            server.write_all(&reply).unwrap();
            let sig = read_message(&mut server).unwrap();
            assert_eq!(sig.msg_type, MSG_SIGNAL);
            assert_eq!(sig.interface.as_deref(), Some("com.canonical.Unity.LauncherEntry"));
            assert_eq!(sig.member.as_deref(), Some("Update"));
        });
        let mut bus = SessionBus::handshake(client).unwrap();
        let body = taskbar_progress::encode_unity_update(
            "application://rustyfiles.desktop",
            taskbar_progress::State::Normal(0.25),
        );
        bus.send_signal("/com/rustyfiles/linux", "com.canonical.Unity.LauncherEntry", "Update", "sa{sv}", &body).unwrap();
        server_thread.join().unwrap();
    }

    #[test]
    fn taskbar_desktop_id_matches_packaged_and_local_entries() {
        let dir = std::env::temp_dir().join(format!("rf-taskbar-id-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let user_data = dir.join("user");
        let sys_data = dir.join("sys");
        std::fs::create_dir_all(user_data.join("applications")).unwrap();
        std::fs::create_dir_all(sys_data.join("applications")).unwrap();
        let dirs = [user_data.clone(), sys_data.clone()];

        // Neither installed: fall back to the packaged name.
        assert_eq!(taskbar_progress::desktop_id_in(None, None, 42, None, &dirs), "rustyfiles.desktop");

        // Local/source install with only com.rustyfiles.linux.desktop.
        std::fs::write(user_data.join("applications/com.rustyfiles.linux.desktop"), "[Desktop Entry]\n").unwrap();
        assert_eq!(taskbar_progress::desktop_id_in(None, None, 42, None, &dirs), "com.rustyfiles.linux.desktop");

        // Packaged .deb/.rpm install alongside a per-user default-fm entry prefers rustyfiles.desktop.
        std::fs::write(sys_data.join("applications/rustyfiles.desktop"), "[Desktop Entry]\n").unwrap();
        assert_eq!(taskbar_progress::desktop_id_in(None, None, 42, None, &dirs), "rustyfiles.desktop");

        // Inherited GIO_LAUNCHED_DESKTOP_FILE from a parent terminal (different PID) is ignored.
        assert_eq!(
            taskbar_progress::desktop_id_in(Some("/usr/share/applications/org.kde.konsole.desktop"), Some(99), 42, None, &dirs),
            "rustyfiles.desktop"
        );

        // Matching PID launcher entry (e.g. AppImageLauncher) wins.
        assert_eq!(
            taskbar_progress::desktop_id_in(
                Some("/home/u/.local/share/applications/appimagekit_1234-rustyfiles.desktop"),
                Some(42),
                42,
                None,
                &dirs,
            ),
            "appimagekit_1234-rustyfiles.desktop"
        );

        // BAMF hint only counts when it names rustyfiles.
        assert_eq!(
            taskbar_progress::desktop_id_in(None, None, 42, Some("/usr/share/applications/other.desktop"), &dirs),
            "rustyfiles.desktop"
        );
        assert_eq!(
            taskbar_progress::desktop_id_in(None, None, 42, Some("/var/lib/snapd/desktop/applications/rustyfiles_rustyfiles.desktop"), &dirs),
            "rustyfiles_rustyfiles.desktop"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
