//! Four independent byte pipes on one sleeping thread. The Dock only decides whether it can
//! take a notice. Dropping the last source wakes the thread even with idle clients connected.

use std::io;
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use tokio::sync::oneshot;
use tokio::time::timeout;
use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::core::PCWSTR;

use super::notice::{self, LINE_LIMIT, Notice};

const INSTANCES: usize = 4;
const READ: Duration = Duration::from_millis(200);
const DECIDE: Duration = Duration::from_millis(70);

pub struct Server {
    _stop: oneshot::Sender<()>,
}

/// Drop for "off". A late answer must never show a second notice after the add-on fell back.
pub struct Request {
    notice: Notice,
    until: Instant,
    shown: oneshot::Sender<()>,
}

impl Request {
    pub fn accept(self) -> Option<Notice> {
        if Instant::now() >= self.until {
            return None;
        }
        self.shown.send(()).ok()?;
        Some(self.notice)
    }
}

#[derive(Default)]
struct Rate(Vec<(String, Instant)>);

impl Rate {
    fn allow(&mut self, app: &str, now: Instant) -> bool {
        self.0.retain(|(_, at)| now.duration_since(*at) < Duration::from_secs(1));
        // An id is supplied by the caller. Rotating ids must not grow the list or flood the Dock.
        if self.0.len() >= 12 || self.0.iter().filter(|(id, _)| id == app).count() >= 3 {
            return false;
        }
        self.0.push((app.to_owned(), now));
        true
    }
}

fn instances(name: &str) -> io::Result<Vec<NamedPipeServer>> {
    let sid = crate::dock::startuser::current_sid().ok_or(io::ErrorKind::PermissionDenied)?;
    // As in statepipe, but there is no access for the administrators group.
    let text = crate::wide::wide(format!("D:P(A;;GA;;;{sid})(A;;GA;;;SY)"));
    let mut sd = PSECURITY_DESCRIPTOR::default();
    unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(PCWSTR(text.as_ptr()), SDDL_REVISION_1, &mut sd, None) }
        .map_err(io::Error::other)?;
    let mut attrs = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd.0, bInheritHandle: false.into() };
    let mut options = ServerOptions::new();
    options.max_instances(INSTANCES).reject_remote_clients(true).in_buffer_size(LINE_LIMIT as u32).out_buffer_size(64);
    let pipes = (0..INSTANCES).map(|i| {
        // Do not join a pipe someone else created. Windows copies the descriptor during creation.
        options.first_pipe_instance(i == 0);
        unsafe { options.create_with_security_attributes_raw(name, std::ptr::from_mut(&mut attrs).cast()) }
    }).collect();
    let _ = unsafe { LocalFree(Some(HLOCAL(sd.0))) };
    pipes
}

/// The callback only posts to the Dock's bounded queue. No pipe work or waiting on the caller.
pub fn serve(post: impl FnMut(Request) + Send + 'static) -> Option<Server> {
    let (stop, mut stopped) = oneshot::channel();
    let thread = std::thread::Builder::new().name("rf-hyperisland-pipe".into()).spawn(move || {
        // A quick off/on must let the previous thread release the name first.
        static OWNER: Mutex<()> = Mutex::new(());
        let _owner = OWNER.lock();
        if !matches!(stopped.try_recv(), Err(oneshot::error::TryRecvError::Empty)) {
            return;
        }
        let name = format!(r"\\.\pipe\rustyfiles-hyperisland-{}", crate::single_instance::session_id());
        if let Err(e) = run(&name, stopped, post) {
            log::warn!("hyperisland: could not serve add-on notices: {e}");
        }
    });
    if let Err(e) = thread {
        log::warn!("hyperisland: could not start the add-on pipe: {e}");
        return None;
    }
    Some(Server { _stop: stop })
}

fn run(name: &str, stopped: oneshot::Receiver<()>, post: impl FnMut(Request) + Send + 'static) -> io::Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    runtime.block_on(async {
        listen(name, post)?;
        let _ = stopped.await;
        Ok(())
    })
}

fn listen(name: &str, post: impl FnMut(Request) + Send + 'static) -> io::Result<()> {
    let shared = Arc::new(Mutex::new((Rate::default(), post)));
    for mut pipe in instances(name)? {
        let shared = shared.clone();
        tokio::spawn(async move {
            loop {
                if pipe.connect().await.is_ok() {
                    serve_one(&mut pipe, &shared).await;
                }
                if pipe.disconnect().is_err() {
                    // A failed instance must not spin on a broken handle.
                    break;
                }
            }
        });
    }
    Ok(())
}

async fn read_line(pipe: &mut NamedPipeServer) -> io::Result<Option<Notice>> {
    let mut line = [0; LINE_LIMIT];
    let mut used = 0;
    while used < line.len() {
        let n = pipe.read(&mut line[used..]).await?;
        if n == 0 {
            break;
        }
        if line[used..used + n].contains(&b'\n') {
            return Ok(notice::parse(&line[..used + n]));
        }
        used += n;
    }
    Ok(None)
}

async fn serve_one(pipe: &mut NamedPipeServer, shared: &Mutex<(Rate, impl FnMut(Request))>) {
    let notice = match timeout(READ, read_line(pipe)).await {
        Ok(Ok(n)) => n,
        Ok(Err(_)) => return,
        Err(_) => None,
    };
    let answer: &[u8] = if let Some(notice) = notice {
        let (shown, reply) = oneshot::channel();
        let now = Instant::now();
        {
            let mut state = shared.lock();
            if state.0.allow(&notice.app, now) {
                (state.1)(Request { notice, until: now + DECIDE, shown });
            } else {
                drop(shown);
            }
        }
        if matches!(timeout(DECIDE, reply).await, Ok(Ok(()))) { b"shown\n" } else { b"off\n" }
    } else {
        b"bad\n"
    };
    if matches!(timeout(Duration::from_millis(15), pipe.write_all(answer)).await, Ok(Ok(()))) {
        // DisconnectNamedPipe discards unread bytes. Give the client time to read and close,
        // draining any excess from an oversized line so the writer can finish and read "bad".
        let _ = timeout(Duration::from_millis(300), tokio::io::copy(pipe, &mut tokio::io::sink())).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::windows::named_pipe::ClientOptions;

    #[test]
    fn a_silent_client_does_not_hold_the_other_instances() {
        let name = format!(r"\\.\pipe\rustyfiles-hyperisland-test-{}", std::process::id());
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(async {
            let mut busy = false;
            listen(&name, move |request| {
                if !busy {
                    let _ = request.accept();
                    busy = true;
                }
            }).unwrap();
            let _silent = ClientOptions::new().open(&name).unwrap();
            let valid = br#"{"v":1,"app":"x","title":"ok"}"#;
            for (line, answer) in [(valid.as_slice(), "shown\n"), (valid.as_slice(), "off\n"), (b"{}".as_slice(), "bad\n")] {
                let mut client = ClientOptions::new().open(&name).unwrap();
                timeout(Duration::from_secs(3), async {
                    client.write_all(line).await.unwrap();
                    client.write_all(b"\n").await.unwrap();
                    let mut buf = vec![0; answer.len()];
                    client.read_exact(&mut buf).await.unwrap();
                    assert_eq!(buf, answer.as_bytes());
                }).await.unwrap();
            }
        });
    }

    #[test]
    fn three_per_rolling_second_and_a_bound_even_with_made_up_ids() {
        let mut rate = Rate::default();
        let start = Instant::now();
        for ms in [0, 100, 900] {
            assert!(rate.allow("a", start + Duration::from_millis(ms)));
        }
        assert!(!rate.allow("a", start + Duration::from_millis(999)));
        assert!(rate.allow("b", start + Duration::from_millis(999)));
        let now = start + Duration::from_secs(1);
        assert!(rate.allow("a", now));
        for i in 0..8 {
            assert!(rate.allow(&i.to_string(), now));
        }
        assert!(!rate.allow("new", now));
        assert!(rate.allow("new", now + Duration::from_secs(1)));
    }

    #[test]
    fn a_notice_the_client_has_given_up_on_does_not_show_later() {
        let notice = notice::parse(b"{\"v\":1,\"app\":\"x\",\"title\":\"ok\"}\n").unwrap();
        let (shown, reply) = oneshot::channel();
        drop(reply);
        assert!(Request { notice: notice.clone(), until: Instant::now() + DECIDE, shown }.accept().is_none());
        let (shown, _reply) = oneshot::channel();
        assert!(Request { notice, until: Instant::now(), shown }.accept().is_none());
    }
}
