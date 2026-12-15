//! Helpers for running socat-rs (and socat) in tests. Listeners always bind
//! to loopback addresses, and every process started here is killed when
//! its handle is dropped.

#![allow(dead_code)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, UdpSocket};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

pub const BIN: &str = env!("CARGO_BIN_EXE_socat-rs");

pub fn free_tcp_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

pub fn free_udp_port() -> u16 {
    UdpSocket::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

pub fn has_ipv6() -> bool {
    TcpListener::bind("[::1]:0").is_ok()
}

/// A finished run.
#[derive(Debug)]
pub struct Out {
    pub status: ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: String,
    pub elapsed: Duration,
}

impl Out {
    pub fn code(&self) -> Option<i32> {
        self.status.code()
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }
}

/// Runs `prog args` with `input` on stdin and waits at most 20 seconds.
pub fn run_prog(prog: &str, args: &[&str], input: &[u8]) -> Out {
    let start = Instant::now();
    let mut child = Command::new(prog)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let data = input.to_vec();
    let writer = thread::spawn(move || {
        let _ = stdin.write_all(&data);
    });
    let mut so = child.stdout.take().unwrap();
    let mut se = child.stderr.take().unwrap();
    let out = thread::spawn(move || {
        let mut v = Vec::new();
        let _ = so.read_to_end(&mut v);
        v
    });
    let err = thread::spawn(move || {
        let mut s = String::new();
        let _ = se.read_to_string(&mut s);
        s
    });
    let status = wait_timeout(&mut child, Duration::from_secs(20));
    let elapsed = start.elapsed();
    writer.join().unwrap();
    Out {
        status,
        stdout: out.join().unwrap(),
        stderr: err.join().unwrap(),
        elapsed,
    }
}

pub fn run(args: &[&str], input: &[u8]) -> Out {
    run_prog(BIN, args, input)
}

fn wait_timeout(child: &mut Child, limit: Duration) -> ExitStatus {
    let end = Instant::now() + limit;
    loop {
        if let Some(st) = child.try_wait().unwrap() {
            return st;
        }
        if Instant::now() > end {
            let _ = child.kill();
            panic!("process {} did not finish in {limit:?}", child.id());
        }
        thread::sleep(Duration::from_millis(5));
    }
}

/// A long-running process, started with -d -d so it reports when it
/// listens. Killed with SIGTERM when dropped.
pub struct Server {
    pub child: Child,
    log: Arc<Mutex<String>>,
    lines: mpsc::Receiver<String>,
}

impl Server {
    /// Starts `prog -d -d args` and waits for a stderr line containing
    /// `ready`.
    pub fn start_prog(prog: &str, args: &[&str], ready: &str) -> Server {
        let mut full = vec!["-d", "-d"];
        full.extend_from_slice(args);
        let mut child = Command::new(prog)
            .args(&full)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let se = child.stderr.take().unwrap();
        let log = Arc::new(Mutex::new(String::new()));
        let (tx, rx) = mpsc::channel();
        let l2 = log.clone();
        thread::spawn(move || {
            for line in BufReader::new(se).lines() {
                let Ok(line) = line else { break };
                l2.lock().unwrap().push_str(&format!("{line}\n"));
                let _ = tx.send(line);
            }
        });
        let s = Server {
            child,
            log,
            lines: rx,
        };
        s.wait_for(ready);
        s
    }

    pub fn start(args: &[&str], ready: &str) -> Server {
        Server::start_prog(BIN, args, ready)
    }

    /// Starts a listener and waits until it listens.
    pub fn listen(args: &[&str]) -> Server {
        Server::start(args, "listening on")
    }

    /// Waits up to 10 seconds for a stderr line containing `want`.
    pub fn wait_for(&self, want: &str) {
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            let left = end.saturating_duration_since(Instant::now());
            match self.lines.recv_timeout(left) {
                Ok(l) if l.contains(want) => return,
                Ok(_) => {}
                Err(_) => panic!("no \"{want}\" from server; log:\n{}", self.log()),
            }
        }
    }

    pub fn log(&self) -> String {
        self.log.lock().unwrap().clone()
    }

    pub fn signal(&self, sig: i32) {
        // SAFETY: sends a signal to our own child.
        unsafe { libc::kill(self.child.id() as i32, sig) };
    }

    /// Waits up to 10 seconds for the process to exit.
    pub fn wait(&mut self) -> ExitStatus {
        wait_timeout(&mut self.child, Duration::from_secs(10))
    }

    /// Stops the process with SIGTERM and returns its status.
    pub fn stop(&mut self) -> ExitStatus {
        if let Ok(Some(st)) = self.child.try_wait() {
            return st;
        }
        self.signal(libc::SIGTERM);
        self.wait()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        if let Ok(None) = self.child.try_wait() {
            self.signal(libc::SIGTERM);
            let end = Instant::now() + Duration::from_secs(3);
            while Instant::now() < end {
                if let Ok(Some(_)) = self.child.try_wait() {
                    return;
                }
                thread::sleep(Duration::from_millis(10));
            }
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

/// The installed socat, if there is one.
pub fn socat() -> Option<String> {
    ["/usr/bin/socat", "/usr/local/bin/socat", "/bin/socat"]
        .into_iter()
        .find(|p| std::path::Path::new(p).exists())
        .map(str::to_string)
}
