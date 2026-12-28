//! The computers of the local network that share files, as they announce themselves over mDNS (`_smb._tcp`): what the Network
//! view lists on Linux. Asked from Avahi with `avahi-browse`, as gvfs.rs runs `gio`, and from GVfs with `gio` itself: a stock
//! GNOME has no `avahi-browse`. A computer that does not announce itself (Windows without mDNS sharing) may not be found; its
//! address can still be typed.

use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// How long the network is listened to at most.
const BROWSE_LIMIT: Duration = Duration::from_secs(10);

/// How long GVfs is waited for at most: its first answer after signing in can take 10 seconds by itself, while it looks for
/// Windows computers; the next ones come at once.
const GIO_LIMIT: Duration = Duration::from_secs(25);

/// How the error of a program that is not there ends: nothing to complain about while the other one answers.
const NOT_INSTALLED: &str = "is not installed";

/// A computer found on the network.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Computer {
    /// The name it announces ("Attic").
    pub name: String,
    /// Its address (`smb://Attic.local`).
    pub uri: String,
}

/// Avahi's escapes in a name: `\032` is a byte in decimal, `\.` the character itself.
fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'\\' || i + 1 >= b.len() {
            out.push(b[i]);
            i += 1;
            continue;
        }
        let code = b.get(i + 1..i + 4).filter(|d| d.iter().all(u8::is_ascii_digit));
        match code.and_then(|d| std::str::from_utf8(d).ok()?.parse::<u8>().ok()) {
            Some(byte) => {
                out.push(byte);
                i += 4;
            }
            None => {
                out.push(b[i + 1]);
                i += 2;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// One resolved line: `=;interface;protocol;name;type;domain;host;address;port;txt`.
fn computer(line: &str) -> Option<Computer> {
    let f: Vec<&str> = line.strip_prefix("=;")?.split(';').collect();
    let (name, host, port) = (f.get(2)?, f.get(5)?, f.get(7)?.parse::<u16>().ok()?);
    Some(Computer { name: unescape(name), uri: address(host, port)? })
}

/// The address of `host`, written the same way whichever tool found it, so that one computer is listed once.
fn address(host: &str, port: u16) -> Option<String> {
    // (the host comes from the network: only what a host name holds goes into the address)
    let v6 = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')).is_some_and(|h| h.parse::<std::net::Ipv6Addr>().is_ok());
    if !v6 && (host.is_empty() || !host.chars().all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_'))) {
        return None;
    }
    let port = if port == 445 { String::new() } else { format!(":{port}") };
    Some(format!("smb://{host}{port}"))
}

/// One line of `gio list -a`: `file name<TAB>size<TAB>(type)<TAB>standard::display-name=Attic standard::target-uri=smb://...`.
/// GVfs lists other things there too (SFTP servers, `smb:///` for the workgroups): only a computer's `smb://` address is taken.
fn gio_computer(line: &str) -> Option<Computer> {
    const NAME: &str = "standard::display-name=";
    const TARGET: &str = "standard::target-uri=";
    let attrs = &line[line.find("\tstandard::")? + 1..];
    // (the name is free text and may hold spaces, or even look like an attribute; an address holds no space. So the
    // address is the last one after the name, or ends at the first space before it.)
    let (name, uri) = match attrs.strip_prefix(TARGET) {
        Some(rest) => {
            let (uri, name) = rest.split_once(' ')?;
            (name.strip_prefix(NAME)?, uri)
        }
        None => {
            let (name, uri) = attrs.strip_prefix(NAME)?.rsplit_once(TARGET)?;
            (name.strip_suffix(' ')?, uri)
        }
    };
    let rest = uri.get(..6).filter(|s| s.eq_ignore_ascii_case("smb://")).map(|_| &uri[6..])?;
    // (a computer may announce a user and a folder too: only where it is counts here)
    let server = rest.split('/').next()?.rsplit('@').next()?;
    let (host, port) = match server.rsplit_once(':') {
        Some((host, port)) if !server.ends_with(']') => (host, port.parse().ok()?),
        _ => (server, 445),
    };
    Some(Computer { name: name.to_string(), uri: address(host, port)? })
}

/// The computers in the text of `avahi-browse -p` or `gio list -a`, once each, by name.
fn parse(out: &str) -> Vec<Computer> {
    let mut found: Vec<Computer> = Vec::new();
    for c in out.lines().filter_map(|l| computer(l).or_else(|| gio_computer(l))) {
        if !found.iter().any(|f| f.uri.eq_ignore_ascii_case(&c.uri)) {
            found.push(c);
        }
    }
    found.sort_by(|a, b| rf_core::sort::natural_cmp(&a.name, &b.name));
    found
}

/// Waits for `child`, stopping it when `cancel` says so or `limit` is over. Whether it ended by itself with an error.
fn wait(child: &mut Child, began: Instant, limit: Duration, cancel: &dyn Fn() -> bool) -> bool {
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return !status.success(),
            Ok(None) => {}
            Err(_) => return true,
        }
        if cancel() || began.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A program asked for the computers, still running.
struct Asked {
    program: &'static str,
    child: Child,
    began: Instant,
    out: Option<JoinHandle<String>>,
    said: Option<JoinHandle<String>>,
}

/// Reads `pipe` on a thread of its own: a full pipe would stop the program.
fn read(mut pipe: impl Read + Send + 'static) -> JoinHandle<String> {
    std::thread::spawn(move || {
        let mut text = Vec::new();
        let _ = pipe.read_to_end(&mut text);
        String::from_utf8_lossy(&text).into_owned()
    })
}

fn start(program: &'static str, args: &[&str]) -> anyhow::Result<Asked> {
    let mut child = Command::new(program)
        .args(args)
        // (errors in English, as in gvfs.rs, and names in UTF-8)
        .env("LC_ALL", "C.UTF-8")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { anyhow::anyhow!("{program} {NOT_INSTALLED}") } else { anyhow::anyhow!("{program}: {e}") })?;
    let (out, said) = (child.stdout.take().map(read), child.stderr.take().map(read));
    Ok(Asked { program, child, began: Instant::now(), out, said })
}

impl Asked {
    fn finish(mut self, limit: Duration, cancel: &dyn Fn() -> bool) -> anyhow::Result<Vec<Computer>> {
        let program = self.program;
        let failed = wait(&mut self.child, self.began, limit, cancel);
        let text = |t: Option<JoinHandle<String>>| t.and_then(|t| t.join().ok()).unwrap_or_default();
        let out = text(self.out);
        // (a line cut where the program was stopped could still read as an address, of another port)
        let found = parse(out.rfind('\n').map_or("", |end| &out[..end]));
        // (Avahi not running: avahi-browse starts, says so and ends with an error. An empty page would look like an empty network.)
        if failed && found.is_empty() {
            let said = text(self.said);
            let said = said.trim().trim_start_matches("gio: ");
            // (gio comes with GLib, on a KDE without GVfs too: it then knows no network:///)
            anyhow::ensure!(program != "gio" || !said.ends_with("not supported"), "GVfs {NOT_INSTALLED}");
            anyhow::bail!("{program}: {}", if said.is_empty() { "failed" } else { said });
        }
        Ok(found)
    }
}

/// Hands over what each of `answers` found as it comes, without what was handed over before. With nothing found, a program
/// that failed is an error; one that is not installed only when no other answered.
fn gather(answers: impl Iterator<Item = anyhow::Result<Vec<Computer>>>, on_found: &mut dyn FnMut(Vec<Computer>)) -> anyhow::Result<usize> {
    let mut found: Vec<Computer> = Vec::new();
    let (mut failed, mut asked) = (Vec::new(), 0);
    for answer in answers {
        asked += 1;
        match answer {
            Ok(mut new) => {
                new.retain(|c| !found.iter().any(|f| f.uri.eq_ignore_ascii_case(&c.uri)));
                found.extend(new.iter().cloned());
                on_found(new);
            }
            Err(e) => failed.push(e.to_string()),
        }
    }
    if failed.len() < asked {
        failed.retain(|why| !why.ends_with(NOT_INSTALLED));
    }
    anyhow::ensure!(!found.is_empty() || failed.is_empty(), "{}", failed.join("; "));
    Ok(found.len())
}

/// Listens to the network for the computers sharing files, giving them to `on_found` as they are found; how many there were.
/// Blocking: off the UI thread.
pub fn computers(cancel: &dyn Fn() -> bool, on_found: &mut dyn FnMut(Vec<Computer>)) -> anyhow::Result<usize> {
    // (both at once; Avahi's answer, the quicker one, does not wait for GVfs's)
    let avahi = start("avahi-browse", &["--terminate", "--parsable", "--resolve", "_smb._tcp"]);
    let gio = start("gio", &["list", "-a", "standard::display-name,standard::target-uri", "network:///"]);
    let answers = [(avahi, BROWSE_LIMIT), (gio, GIO_LIMIT)].into_iter().map(|(asked, limit)| asked?.finish(limit, cancel));
    gather(answers, on_found)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn computer(name: &str, uri: &str) -> Computer {
        Computer { name: name.into(), uri: uri.into() }
    }

    #[test]
    fn resolved_services_become_computers_once_each_by_name() {
        let out = "+;eno1;IPv4;Tower;_smb._tcp;local\n\
                   =;eno1;IPv4;Tower;_smb._tcp;local;Tower.local;10.0.0.5;445;\n\
                   =;eno1;IPv6;Tower;_smb._tcp;local;Tower.local;fe80::1;445;\n\
                   =;eno1;IPv4;Attic;_smb._tcp;local;Attic.local;10.0.0.9;445;\n";
        assert_eq!(parse(out), vec![computer("Attic", "smb://Attic.local"), computer("Tower", "smb://Tower.local")]);
        assert_eq!(parse(""), Vec::new());
    }

    #[test]
    fn another_port_is_written_in_the_address() {
        let out = "=;eno1;IPv4;box;_smb._tcp;local;box.local;10.0.0.2;1445;\n";
        assert_eq!(parse(out), vec![computer("box", "smb://box.local:1445")]);
    }

    #[test]
    fn escaped_names_are_read() {
        assert_eq!(unescape("Mac\\032de\\032L\\195\\169a"), "Mac de Léa");
        assert_eq!(unescape("a\\.b\\\\c"), "a.b\\c");
    }

    #[test]
    fn a_host_name_that_could_change_the_address_is_left_out() {
        let out = "=;eno1;IPv4;bad;_smb._tcp;local;evil.local/share@x;10.0.0.3;445;\n";
        assert_eq!(parse(out), Vec::new());
    }

    /// A line as `gio list -a` prints it.
    fn gio_line(attrs: &str) -> String {
        format!("dnssd-server-x._smb._tcp\t0\t(shortcut)\t{attrs}\n")
    }

    #[test]
    fn gio_lines_become_computers_once_each_by_name() {
        let out = gio_line("standard::display-name=Tower standard::target-uri=smb://Tower.local:445/")
            + &gio_line("standard::target-uri=smb://attic-2.local:445/ standard::display-name=The old attic")
            + &gio_line("standard::display-name=Tower standard::target-uri=smb://tower.local/")
            + &gio_line("standard::display-name=box standard::target-uri=smb://box.local:1445/");
        let expected = vec![computer("box", "smb://box.local:1445"), computer("The old attic", "smb://attic-2.local"), computer("Tower", "smb://Tower.local")];
        assert_eq!(parse(&out), expected);
        assert_eq!(parse(""), Vec::new());
    }

    #[test]
    fn a_name_that_looks_like_an_attribute_is_only_a_name() {
        let name = "a standard::target-uri=smb://other.local/ b";
        let expected = vec![computer(name, "smb://box.local")];
        assert_eq!(parse(&gio_line(&format!("standard::display-name={name} standard::target-uri=smb://box.local:445/"))), expected);
        assert_eq!(parse(&gio_line(&format!("standard::target-uri=smb://box.local:445/ standard::display-name={name}"))), expected);
    }

    #[test]
    fn only_the_server_of_an_address_is_taken() {
        for (uri, expected) in [
            ("smb://nas.local/share", "smb://nas.local"),
            ("smb://me@nas.local:1445/a/b@c", "smb://nas.local:1445"),
            ("smb://[fe80::1]", "smb://[fe80::1]"),
            ("smb://[fe80::1]:1445/", "smb://[fe80::1]:1445"),
        ] {
            assert_eq!(parse(&gio_line(&format!("standard::display-name=x standard::target-uri={uri}"))), vec![computer("x", expected)]);
        }
    }

    #[test]
    fn what_gio_lists_beside_computers_is_left_out() {
        for uri in ["smb:///", "sftp://box.local:22/", "smb://me@/", "smb://box.local?x/", "smb://[box]/", "smb://[fe80::1/", "smb://[fe80::1]x/", "smb://box.local:x/", "smb://box.local:445:1/", "é", ""] {
            assert_eq!(parse(&gio_line(&format!("standard::display-name=x standard::target-uri={uri}"))), Vec::new(), "{uri}");
        }
        assert_eq!(parse(&gio_line("standard::display-name=no address")), Vec::new());
        assert_eq!(parse("smb-root\t0\t(shortcut)\n"), Vec::new());
    }

    /// What `gather` handed over, and how it ended.
    fn gathered(answers: Vec<Result<Vec<Computer>, &str>>) -> (Vec<String>, Result<usize, String>) {
        let mut names = Vec::new();
        let answers = answers.into_iter().map(|a| a.map_err(|e| anyhow::anyhow!("{e}")));
        let end = gather(answers, &mut |new| names.extend(new.into_iter().map(|c| c.name)));
        (names, end.map_err(|e| e.to_string()))
    }

    #[test]
    fn a_computer_both_programs_find_is_listed_once() {
        let avahi = vec![computer("Tower", "smb://Tower.local")];
        let gio = vec![computer("Attic", "smb://attic.local"), computer("Tower", "smb://tower.local")];
        assert_eq!(gathered(vec![Ok(avahi), Ok(gio)]), (vec!["Tower".into(), "Attic".into()], Ok(2)));
    }

    #[test]
    fn a_network_that_could_not_be_asked_is_not_an_empty_one() {
        let (no_avahi, no_gvfs) = ("avahi-browse is not installed", "GVfs is not installed");
        assert_eq!(gathered(vec![Err(no_avahi), Ok(vec![])]).1, Ok(0));
        assert_eq!(gathered(vec![Ok(vec![]), Err(no_gvfs)]).1, Ok(0));
        assert_eq!(gathered(vec![Err(no_avahi), Err(no_gvfs)]).1, Err(format!("{no_avahi}; {no_gvfs}")));
        assert_eq!(gathered(vec![Err("avahi-browse: Daemon not running"), Ok(vec![])]).1, Err("avahi-browse: Daemon not running".into()));
        assert_eq!(gathered(vec![Err("avahi-browse: Daemon not running"), Ok(vec![computer("a", "smb://a")])]).1, Ok(1));
    }

    /// The answer of a shell script that stands for one of the programs.
    fn finished(program: &'static str, script: &str, limit: Duration) -> Result<Vec<Computer>, String> {
        let asked = Asked { program, ..start("sh", &["-c", script]).unwrap() };
        asked.finish(limit, &|| false).map_err(|e| e.to_string())
    }

    #[test]
    fn a_program_that_failed_says_why() {
        let limit = Duration::from_secs(10);
        assert_eq!(finished("avahi-browse", "echo Daemon not running >&2; exit 1", limit), Err("avahi-browse: Daemon not running".into()));
        assert_eq!(finished("gio", "echo gio: network:///: Timed out >&2; exit 2", limit), Err("gio: network:///: Timed out".into()));
        assert_eq!(finished("gio", "echo gio: network:///: Operation not supported >&2; exit 2", limit), Err("GVfs is not installed".into()));
        assert_eq!(start("rustyfiles-no-such-program", &[]).err().unwrap().to_string(), "rustyfiles-no-such-program is not installed");
    }

    #[test]
    fn a_line_cut_by_the_limit_is_no_computer() {
        let line = |name: &str| format!("x\\t0\\t(shortcut)\\tstandard::display-name={name} standard::target-uri=smb://{name}.local:14");
        let script = format!("printf '{}50/\\n{}'; exec sleep 20", line("whole"), line("cut"));
        assert_eq!(finished("gio", &script, Duration::from_secs(1)), Ok(vec![computer("whole", "smb://whole.local:1450")]));
    }

    /// Needs Avahi or GVfs and a computer sharing files: `cargo test -p rf-linux discovery -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn the_real_network_is_listened_to() {
        let mut found = Vec::new();
        computers(&|| false, &mut |new| found.extend(new)).unwrap();
        println!("{found:?}");
        assert!(!found.is_empty());
    }
}
