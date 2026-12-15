//! Opening addresses, and reading and writing the endpoints they give.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream, ToSocketAddrs, UdpSocket};
use std::os::fd::{AsRawFd, OwnedFd, RawFd};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::fs::{FileTypeExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{self as unix, UnixDatagram, UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use rustls::{ClientConnection, Connection, ServerConnection};
use socket2::{Domain, Protocol, Socket, Type};

use crate::address::{Address, Family, Opts, Ty, words};
use crate::opts::Ip;
use crate::sys::{self, Forked};
use crate::tls::{self, bare_host};
use crate::{notice, warning};

/// What the transfer needs from an address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Read,
    Write,
    Both,
}

impl Mode {
    fn reads(self) -> bool {
        self != Mode::Write
    }

    fn writes(self) -> bool {
        self != Mode::Read
    }

    fn words(self) -> &'static str {
        match self {
            Mode::Read => "reading",
            Mode::Write => "writing",
            Mode::Both => "reading and writing",
        }
    }
}

/// Settings from the command line that addresses need.
#[derive(Debug, Clone, Copy)]
pub struct Ctx {
    pub ip: Ip,
}

/// Why an address could not be opened.
#[derive(Debug)]
pub enum Fail {
    Error(String),
    /// A signal asked the process to stop.
    Signal(i32),
}

impl From<String> for Fail {
    fn from(s: String) -> Self {
        Fail::Error(s)
    }
}

/// Result of a read.
#[derive(Debug, PartialEq, Eq)]
pub enum Got {
    Data(usize),
    Eof,
    /// Nothing to pass on yet (a TLS record not complete, an empty
    /// datagram).
    Nothing,
}

enum Io {
    /// Plain descriptors. `shut`: `wr` is a socket that takes
    /// shutdown(SHUT_WR). `tty`: EIO means the other side closed.
    /// `stdout`: `wr` is a copy of descriptor 1.
    Fds {
        rd: Option<File>,
        wr: Option<File>,
        shut: bool,
        tty: bool,
        stdout: bool,
    },
    Udp {
        sock: UdpSocket,
        connected: bool,
        peer: Option<SocketAddr>,
        /// Replies go to whoever sent the last packet.
        learn: bool,
    },
    Tls(Box<TlsIo>),
    Closed,
}

struct TlsIo {
    sock: TcpStream,
    conn: Connection,
}

/// An opened address.
pub struct Endpoint {
    io: Io,
    pub readable: bool,
    pub writable: bool,
    /// Data may be waiting in a buffer, so read without polling.
    pub pending: bool,
    child: Option<Child>,
    unlink: Vec<PathBuf>,
    keep: Vec<File>,
    stdio: bool,
}

impl Endpoint {
    fn new(io: Io, mode: Mode) -> Self {
        Endpoint {
            io,
            readable: mode.reads(),
            writable: mode.writes(),
            pending: false,
            child: None,
            unlink: Vec::new(),
            keep: Vec::new(),
            stdio: false,
        }
    }

    fn fds(rd: Option<File>, wr: Option<File>, mode: Mode) -> Self {
        Endpoint::new(
            Io::Fds {
                rd,
                wr,
                shut: false,
                tty: false,
                stdout: false,
            },
            mode,
        )
    }

    /// A socket used for both directions, half-closed with shutdown.
    fn socket(fd: OwnedFd, mode: Mode) -> io::Result<Self> {
        let rd = File::from(fd);
        let wr = rd.try_clone()?;
        Ok(Endpoint::new(
            Io::Fds {
                rd: Some(rd),
                wr: Some(wr),
                shut: true,
                tty: false,
                stdout: false,
            },
            mode,
        ))
    }

    /// A terminal or file used for both directions through one descriptor.
    fn same(file: File, tty: bool, mode: Mode) -> io::Result<Self> {
        let wr = file.try_clone()?;
        Ok(Endpoint::new(
            Io::Fds {
                rd: Some(file),
                wr: Some(wr),
                shut: false,
                tty,
                stdout: false,
            },
            mode,
        ))
    }

    /// The descriptor polled for reading.
    pub fn read_fd(&self) -> RawFd {
        match &self.io {
            Io::Fds { rd: Some(f), .. } => f.as_raw_fd(),
            Io::Udp { sock, .. } => sock.as_raw_fd(),
            Io::Tls(t) => t.sock.as_raw_fd(),
            _ => -1,
        }
    }

    /// The descriptors as socat names them in messages: 0 and 1 for stdio.
    pub fn shown_fds(&self) -> (RawFd, RawFd) {
        if self.stdio {
            let r = if self.readable { 0 } else { -1 };
            let w = if self.writable { 1 } else { -1 };
            return (r, w);
        }
        (self.read_fd(), self.write_fd())
    }

    /// The descriptor written to, for messages.
    pub fn write_fd(&self) -> RawFd {
        match &self.io {
            Io::Fds { wr: Some(f), .. } => f.as_raw_fd(),
            Io::Fds { wr: None, .. } | Io::Closed => -1,
            _ => self.read_fd(),
        }
    }

    /// Reads what is there. `ready`: poll said the descriptor is readable.
    pub fn read(&mut self, buf: &mut [u8], ready: bool) -> io::Result<Got> {
        match &mut self.io {
            Io::Fds {
                rd: Some(f), tty, ..
            } => match f.read(buf) {
                Ok(0) => Ok(Got::Eof),
                Ok(n) => Ok(Got::Data(n)),
                Err(e) if *tty && e.raw_os_error() == Some(libc::EIO) => Ok(Got::Eof),
                Err(e) if is_retry(&e) => Ok(Got::Nothing),
                Err(e) => Err(e),
            },
            Io::Udp {
                sock, peer, learn, ..
            } => match sock.recv_from(buf) {
                Ok((0, _)) => Ok(Got::Nothing),
                Ok((n, from)) => {
                    if *learn && *peer != Some(from) {
                        notice!("receiving packets from {}", af(&from));
                        *peer = Some(from);
                    }
                    Ok(Got::Data(n))
                }
                Err(e) if is_retry(&e) => Ok(Got::Nothing),
                Err(e) => Err(e),
            },
            Io::Tls(t) => t.read(buf, ready, &mut self.pending),
            _ => Ok(Got::Eof),
        }
    }

    pub fn write_all(&mut self, buf: &[u8]) -> io::Result<()> {
        match &mut self.io {
            Io::Fds { wr: Some(f), .. } => f.write_all(buf),
            Io::Udp {
                sock,
                connected,
                peer,
                ..
            } => {
                if *connected {
                    sock.send(buf).map(|_| ())
                } else if let Some(p) = peer {
                    sock.send_to(buf, *p).map(|_| ())
                } else {
                    warning!("no peer address yet, dropping {} bytes", buf.len());
                    Ok(())
                }
            }
            Io::Tls(t) => t.write_all(buf),
            _ => Err(io::Error::from(io::ErrorKind::BrokenPipe)),
        }
    }

    /// Tells the peer no more data comes: shutdown for sockets, close for
    /// pipes. Terminals and files cannot be half-closed.
    pub fn shutdown_write(&mut self) {
        match &mut self.io {
            Io::Fds {
                wr, shut, stdout, ..
            } => {
                if let Some(f) = wr.take()
                    && *shut
                {
                    let _ = sys::shutdown_write(f.as_raw_fd());
                }
                if *stdout {
                    // Descriptor 1 itself has to go for the reader to see
                    // EOF; /dev/null takes its place.
                    if let Ok(null) = OpenOptions::new().write(true).open("/dev/null") {
                        // SAFETY: replaces descriptor 1, which nothing here owns.
                        unsafe { libc::dup2(null.as_raw_fd(), 1) };
                    }
                }
            }
            Io::Tls(t) => {
                t.conn.send_close_notify();
                let _ = t.flush();
                let _ = t.sock.shutdown(std::net::Shutdown::Write);
            }
            _ => {}
        }
    }

    /// Closes the endpoint and reaps its child process. Returns a warning
    /// when the child exited with a failure status on its own, before its
    /// channel was closed here.
    pub fn finish(&mut self) -> Option<String> {
        let mut child = self.child.take();
        let mut warn = None;
        let mut done = false;
        if let Some(c) = &mut child {
            for _ in 0..10 {
                if let Ok(Some(st)) = c.try_wait() {
                    done = true;
                    if let Some(code) = st.code().filter(|&c| c != 0) {
                        warn = Some(format!(
                            "waitpid(): child {} exited with status {code}",
                            c.id()
                        ));
                    }
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        self.io = Io::Closed;
        self.keep.clear();
        if let Some(c) = &mut child
            && !done
        {
            for _ in 0..20 {
                if !matches!(c.try_wait(), Ok(None)) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        warn
    }
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        for p in &self.unlink {
            let _ = fs::remove_file(p);
        }
    }
}

fn is_retry(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
    )
}

impl TlsIo {
    fn flush(&mut self) -> io::Result<()> {
        while self.conn.wants_write() {
            self.conn.write_tls(&mut self.sock)?;
        }
        Ok(())
    }

    fn plaintext(&mut self, buf: &mut [u8], pending: &mut bool) -> io::Result<Option<Got>> {
        match self.conn.reader().read(buf) {
            Ok(0) => Ok(Some(Got::Eof)),
            Ok(n) => {
                *pending = true;
                Ok(Some(Got::Data(n)))
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(None),
            // TCP EOF without close_notify.
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => Ok(Some(Got::Eof)),
            Err(e) => Err(e),
        }
    }

    fn read(&mut self, buf: &mut [u8], ready: bool, pending: &mut bool) -> io::Result<Got> {
        if let Some(g) = self.plaintext(buf, pending)? {
            return Ok(g);
        }
        *pending = false;
        if !ready {
            return Ok(Got::Nothing);
        }
        let n = match self.conn.read_tls(&mut self.sock) {
            Ok(n) => n,
            Err(e) if is_retry(&e) => return Ok(Got::Nothing),
            Err(e) => return Err(e),
        };
        let processed = self.conn.process_new_packets();
        // Alerts and handshake messages go out even when processing failed.
        let _ = self.flush();
        processed.map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        match self.plaintext(buf, pending)? {
            Some(g) => Ok(g),
            None if n == 0 => Ok(Got::Eof),
            None => Ok(Got::Nothing),
        }
    }

    fn write_all(&mut self, buf: &[u8]) -> io::Result<()> {
        self.conn.writer().write_all(buf)?;
        self.flush()
    }

    fn handshake(&mut self) -> io::Result<()> {
        while self.conn.is_handshaking() {
            self.conn.complete_io(&mut self.sock)?;
        }
        self.flush()
    }
}

/// `AF=2 127.0.0.1:80`, as socat prints socket addresses.
pub fn af(sa: &SocketAddr) -> String {
    match sa {
        SocketAddr::V4(_) => format!("AF=2 {sa}"),
        SocketAddr::V6(_) => format!("AF=10 {sa}"),
    }
}

/// io::Error text without the "(os error N)" suffix.
pub fn text(e: &io::Error) -> String {
    let s = e.to_string();
    match s.find(" (os error ") {
        Some(i) => s[..i].to_string(),
        None => s,
    }
}

/// A port number or a service name from /etc/services.
pub fn port(p: &str, proto: &str) -> Result<u16, String> {
    if let Ok(n) = p.parse::<u16>() {
        return Ok(n);
    }
    let services = fs::read_to_string("/etc/services").unwrap_or_default();
    service(&services, p, proto).ok_or_else(|| format!("unknown service \"{p}\""))
}

fn service(table: &str, name: &str, proto: &str) -> Option<u16> {
    for line in table.lines() {
        let line = line.split('#').next().unwrap_or("");
        let mut f = line.split_whitespace();
        let (Some(n), Some(pp)) = (f.next(), f.next()) else {
            continue;
        };
        let Some((num, pr)) = pp.split_once('/') else {
            continue;
        };
        if pr == proto && (n == name || f.any(|a| a == name)) {
            return num.parse().ok();
        }
    }
    None
}

fn family_ok(sa: &SocketAddr, fam: Family) -> bool {
    match fam {
        Family::Any => true,
        Family::V4 => sa.is_ipv4(),
        Family::V6 => sa.is_ipv6(),
    }
}

/// Addresses for host and port, the preferred IP version first.
pub fn resolve(
    host: &str,
    p: &str,
    fam: Family,
    ip: Ip,
    proto: &str,
) -> Result<Vec<SocketAddr>, String> {
    let n = port(p, proto)?;
    let h = bare_host(host);
    let mut list: Vec<SocketAddr> = (h, n)
        .to_socket_addrs()
        .map_err(|e| format!("{h}: {}", text(&e)))?
        .filter(|sa| family_ok(sa, fam))
        .collect();
    list.sort_by_key(|sa| match ip {
        Ip::V4 => sa.is_ipv6(),
        Ip::V6 => sa.is_ipv4(),
    });
    if list.is_empty() {
        return Err(format!("{h}: no address of the requested IP version"));
    }
    Ok(list)
}

/// The local address of a listener: `bind` (host only) or the wildcard
/// address of the IP version asked for.
fn listen_addr(
    p: &str,
    fam: Family,
    ip: Ip,
    bind: Option<&str>,
    proto: &str,
) -> Result<SocketAddr, String> {
    let n = port(p, proto)?;
    if let Some(b) = bind {
        let host = match b.parse::<SocketAddr>() {
            Ok(sa) => sa.ip().to_string(),
            Err(_) => b.to_string(),
        };
        return resolve(&host, &n.to_string(), fam, ip, proto).map(|l| l[0]);
    }
    let v6 = fam == Family::V6 || (fam == Family::Any && ip == Ip::V6);
    let any: IpAddr = if v6 {
        Ipv6Addr::UNSPECIFIED.into()
    } else {
        Ipv4Addr::UNSPECIFIED.into()
    };
    Ok(SocketAddr::new(any, n))
}

/// The local address of `bind=` for a client socket: `host`, `host:port`
/// or `[v6]:port`.
fn bind_addr(b: &str, fam: Family, ip: Ip, proto: &str) -> Result<SocketAddr, String> {
    if let Ok(sa) = b.parse::<SocketAddr>() {
        return Ok(sa);
    }
    if let Ok(a) = bare_host(b).parse::<IpAddr>() {
        return Ok(SocketAddr::new(a, 0));
    }
    match b.rsplit_once(':') {
        Some((h, p)) if !h.contains(':') => Ok(resolve(h, p, fam, ip, proto)?[0]),
        _ => Ok(resolve(b, "0", fam, ip, proto)?[0]),
    }
}

fn domain(sa: &SocketAddr) -> Domain {
    if sa.is_ipv4() {
        Domain::IPV4
    } else {
        Domain::IPV6
    }
}

fn interrupted(e: &io::Error) -> Option<Fail> {
    (e.kind() == io::ErrorKind::Interrupted)
        .then(sys::stop_signal)
        .flatten()
        .map(Fail::Signal)
}

/// Waits for a listening descriptor; a signal ends the wait.
fn wait(fd: RawFd) -> Result<(), Fail> {
    loop {
        match sys::wait_readable(fd) {
            Ok(()) => return Ok(()),
            Err(e) => {
                if let Some(f) = interrupted(&e) {
                    return Err(f);
                }
                if e.kind() != io::ErrorKind::Interrupted {
                    return Err(Fail::Error(format!("poll(): {}", text(&e))));
                }
            }
        }
    }
}

/// Accepts connections; with `fork`, a child process handles each one and
/// the parent keeps listening, so only children return. Returns the
/// connection and whether this process is a forked child.
fn accept_loop<C>(
    fd: RawFd,
    fork: bool,
    mut accept: impl FnMut() -> io::Result<(C, String)>,
) -> Result<(C, bool), Fail> {
    if fork {
        sys::reap_children(true);
    }
    loop {
        wait(fd)?;
        let (conn, desc) = match accept() {
            Ok(c) => c,
            Err(e) if is_retry(&e) => continue,
            Err(e) => return Err(Fail::Error(format!("accept(): {}", text(&e)))),
        };
        notice!("accepting connection from {desc}");
        if !fork {
            return Ok((conn, false));
        }
        match sys::fork().map_err(|e| Fail::Error(format!("fork(): {}", text(&e))))? {
            Forked::Child => {
                sys::reap_children(false);
                return Ok((conn, true));
            }
            Forked::Parent(pid) => {
                notice!("forked off child process {pid}");
                drop(conn);
            }
        }
        if let Some(s) = sys::stop_signal() {
            return Err(Fail::Signal(s));
        }
    }
}

/// Opens `a` for `mode`.
pub fn open(a: &Address, mode: Mode, ctx: &Ctx) -> Result<Endpoint, Fail> {
    let o = &a.opts;
    let p = |i: usize| a.params[i].as_str();
    match a.ty {
        Ty::Stdio | Ty::Stdin | Ty::Stdout => open_stdio(a.ty, mode),
        Ty::Open | Ty::Create | Ty::Gopen => open_file(a, mode),
        Ty::Pipe if a.params.is_empty() => {
            notice!("creating an unnamed pipe");
            let (r, w) = sys::pipe().map_err(|e| format!("pipe(): {}", text(&e)))?;
            Ok(Endpoint::fds(Some(r), Some(w), mode))
        }
        Ty::Pipe => open_fifo(p(0), o, mode),
        Ty::Exec | Ty::System => open_exec(a, mode),
        Ty::Pty => open_pty(o, mode),
        Ty::Tcp(fam) => {
            let s = tcp_connect(a, p(0), p(1), fam, ctx)?;
            Ok(Endpoint::socket(s.into(), mode).map_err(|e| e.to_string())?)
        }
        Ty::TcpListen(fam) => {
            let (s, _) = tcp_accept(a, p(0), fam, ctx)?;
            Ok(Endpoint::socket(s.into(), mode).map_err(|e| e.to_string())?)
        }
        Ty::Openssl => open_tls_client(a, ctx, mode),
        Ty::OpensslListen => open_tls_server(a, ctx, mode),
        Ty::Udp(fam) | Ty::UdpSendto(fam) => {
            let peer = resolve(p(0), p(1), fam, ctx.ip, "udp")?[0];
            let local = match &o.bind {
                Some(b) => bind_addr(b, fam, ctx.ip, "udp")?,
                None if peer.is_ipv4() => SocketAddr::new(Ipv4Addr::UNSPECIFIED.into(), 0),
                None => SocketAddr::new(Ipv6Addr::UNSPECIFIED.into(), 0),
            };
            let sock = UdpSocket::bind(local)
                .map_err(|e| format!("bind({}): {}", af(&local), text(&e)))?;
            let connected = matches!(a.ty, Ty::Udp(_));
            if connected {
                sock.connect(peer)
                    .map_err(|e| format!("{}: {}", a.name(), text(&e)))?;
            }
            notice!("sending to {}", af(&peer));
            Ok(Endpoint::new(
                Io::Udp {
                    sock,
                    connected,
                    peer: Some(peer),
                    learn: false,
                },
                mode,
            ))
        }
        Ty::UdpListen(fam) | Ty::UdpRecvfrom(fam) => {
            let sa = listen_addr(p(0), fam, ctx.ip, o.bind.as_deref(), "udp")?;
            let s = Socket::new(domain(&sa), Type::DGRAM, Some(Protocol::UDP))
                .map_err(|e| format!("socket(): {}", text(&e)))?;
            if o.reuseaddr == Some(true) {
                let _ = s.set_reuse_address(true);
            }
            s.bind(&sa.into())
                .map_err(|e| format!("bind({}): {}", af(&sa), text(&e)))?;
            notice!("listening on {}", af(&sa));
            let sock: UdpSocket = s.into();
            if matches!(a.ty, Ty::UdpRecvfrom(_)) {
                return Ok(Endpoint::new(
                    Io::Udp {
                        sock,
                        connected: false,
                        peer: None,
                        learn: true,
                    },
                    mode,
                ));
            }
            let mut peek = [0u8; 1];
            let peer = loop {
                wait(sock.as_raw_fd())?;
                match sock.peek_from(&mut peek) {
                    Ok((_, from)) => break from,
                    Err(e) if is_retry(&e) => continue,
                    Err(e) => return Err(Fail::Error(format!("recvfrom(): {}", text(&e)))),
                }
            };
            notice!("accepting UDP connection from {}", af(&peer));
            sock.connect(peer)
                .map_err(|e| format!("connect({}): {}", af(&peer), text(&e)))?;
            Ok(Endpoint::new(
                Io::Udp {
                    sock,
                    connected: true,
                    peer: None,
                    learn: false,
                },
                mode,
            ))
        }
        Ty::UnixConnect | Ty::AbstractConnect => {
            notice!("opening connection to {}", a.name());
            let s = unix_connect(a)?;
            Ok(Endpoint::socket(s.into(), mode).map_err(|e| e.to_string())?)
        }
        Ty::UnixClient | Ty::AbstractClient => unix_client(a, mode),
        Ty::UnixListen | Ty::AbstractListen => unix_accept(a, mode),
    }
}

fn open_stdio(ty: Ty, mode: Mode) -> Result<Endpoint, Fail> {
    let (can_read, can_write, what) = match ty {
        Ty::Stdin => (true, false, "reading from stdin"),
        Ty::Stdout => (false, true, "writing to stdout"),
        _ => (true, true, "reading from and writing to stdio"),
    };
    notice!("{what}");
    let dup = |fd: RawFd| -> Result<File, Fail> {
        // SAFETY: duplicates a descriptor the process was started with.
        let n = unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 3) };
        if n < 0 {
            return Err(Fail::Error(format!(
                "dup({fd}): {}",
                text(&io::Error::last_os_error())
            )));
        }
        // SAFETY: n is a new descriptor owned here.
        Ok(unsafe { <File as std::os::fd::FromRawFd>::from_raw_fd(n) })
    };
    let rd = if can_read && mode.reads() {
        Some(dup(0)?)
    } else {
        None
    };
    let wr = if can_write && mode.writes() {
        Some(dup(1)?)
    } else {
        None
    };
    let mut ep = Endpoint::new(
        Io::Fds {
            rd,
            wr,
            shut: false,
            tty: false,
            stdout: can_write && mode.writes(),
        },
        mode,
    );
    limit(&mut ep, mode, can_read, can_write)?;
    ep.stdio = true;
    Ok(ep)
}

/// Narrows an endpoint that only supports one direction, warning as socat
/// does when it is used for both.
fn limit(ep: &mut Endpoint, mode: Mode, can_read: bool, can_write: bool) -> Result<(), Fail> {
    if mode == Mode::Both && can_read != can_write {
        let only = if can_read { "read-only" } else { "write-only" };
        warning!("address is opened in read-write mode but only supports {only}");
    }
    if (mode == Mode::Read && !can_read) || (mode == Mode::Write && !can_write) {
        let only = if can_read { "read-only" } else { "write-only" };
        return Err(Fail::Error(format!(
            "address is opened in {}-only mode but only supports {only}",
            if mode == Mode::Read { "read" } else { "write" }
        )));
    }
    ep.readable &= can_read;
    ep.writable &= can_write;
    Ok(())
}

fn file_options(mode: Mode) -> OpenOptions {
    let mut oo = OpenOptions::new();
    oo.read(mode.reads()).write(mode.writes());
    oo
}

fn open_file(a: &Address, mode: Mode) -> Result<Endpoint, Fail> {
    let o = &a.opts;
    let path = a.params[0].as_str();
    if o.unlink_early {
        let _ = fs::remove_file(path);
    }
    if a.ty == Ty::Gopen && fs::metadata(path).is_ok_and(|m| m.file_type().is_socket()) {
        return unix_client(a, mode);
    }
    let (can_read, can_write) = if a.ty == Ty::Create {
        (false, true)
    } else {
        (true, true)
    };
    let eff = if a.ty == Ty::Create {
        if mode == Mode::Read {
            Mode::Read
        } else {
            Mode::Write
        }
    } else {
        mode
    };
    let mut flags = 0;
    if o.creat || a.ty != Ty::Open {
        flags |= libc::O_CREAT;
    }
    if o.excl {
        flags |= libc::O_EXCL;
    }
    if o.trunc || (a.ty == Ty::Create && !o.append) {
        flags |= libc::O_TRUNC;
    }
    if o.append || a.ty == Ty::Gopen {
        flags |= libc::O_APPEND;
    }
    let mut ep = Endpoint::fds(None, None, mode);
    limit(&mut ep, mode, can_read, can_write)?;
    notice!("opening \"{path}\" for {}", eff.words());
    let f = file_options(eff)
        .custom_flags(flags)
        .mode(o.mode.unwrap_or(0o666))
        .open(path)
        .map_err(|e| format!("open(\"{path}\"): {}", text(&e)))?;
    let (rd, wr) = match eff {
        Mode::Read => (Some(f), None),
        Mode::Write => (None, Some(f)),
        Mode::Both => {
            let w = f.try_clone().map_err(|e| e.to_string())?;
            (Some(f), Some(w))
        }
    };
    ep.io = Io::Fds {
        rd,
        wr,
        shut: false,
        tty: false,
        stdout: false,
    };
    if o.unlink_close == Some(true) {
        ep.unlink.push(PathBuf::from(path));
    }
    Ok(ep)
}

fn open_fifo(path: &str, o: &Opts, mode: Mode) -> Result<Endpoint, Fail> {
    if o.unlink_early {
        let _ = fs::remove_file(path);
    }
    if !Path::new(path).exists() {
        sys::mkfifo(path, o.mode.unwrap_or(0o666))
            .map_err(|e| format!("mkfifo(\"{path}\"): {}", text(&e)))?;
    }
    notice!("opening named pipe \"{path}\" for {}", mode.words());
    let f = file_options(mode)
        .open(path)
        .map_err(|e| format!("open(\"{path}\"): {}", text(&e)))?;
    let mut ep = match mode {
        Mode::Read => Endpoint::fds(Some(f), None, mode),
        Mode::Write => Endpoint::fds(None, Some(f), mode),
        Mode::Both => Endpoint::same(f, false, mode).map_err(|e| e.to_string())?,
    };
    if o.unlink_close.unwrap_or(true) {
        ep.unlink.push(PathBuf::from(path));
    }
    Ok(ep)
}

fn open_pty(o: &Opts, mode: Mode) -> Result<Endpoint, Fail> {
    let (master, name) = sys::open_pty().map_err(|e| format!("openpty(): {}", text(&e)))?;
    // The slave stays open here, so the pty survives programs that open
    // and close it.
    let slave = sys::open_slave(&name).map_err(|e| format!("open(\"{name}\"): {}", text(&e)))?;
    sys::set_tty(slave.as_raw_fd(), o.raw, o.echo)
        .map_err(|e| format!("tcsetattr(): {}", text(&e)))?;
    notice!("PTY is {name}");
    let mut ep = Endpoint::same(File::from(master), true, mode).map_err(|e| e.to_string())?;
    ep.keep.push(slave);
    if let Some(link) = &o.link {
        if fs::symlink_metadata(link).is_ok_and(|m| m.file_type().is_symlink()) {
            let _ = fs::remove_file(link);
        }
        std::os::unix::fs::symlink(&name, link)
            .map_err(|e| format!("symlink(\"{name}\", \"{link}\"): {}", text(&e)))?;
        if o.unlink_close.unwrap_or(true) {
            ep.unlink.push(PathBuf::from(link));
        }
    }
    Ok(ep)
}

fn open_exec(a: &Address, mode: Mode) -> Result<Endpoint, Fail> {
    let o = &a.opts;
    let line = a.params[0].as_str();
    let mut cmd = if a.ty == Ty::System {
        let mut c = Command::new("/bin/sh");
        c.arg("-c").arg(line);
        c
    } else {
        let w = words(line).map_err(|e| format!("EXEC: {e}"))?;
        let mut c = Command::new(&w[0]);
        if let Some((_, base)) = w[0].rsplit_once('/') {
            c.arg0(base);
        }
        c.args(&w[1..]);
        c
    };
    let how = if o.pty {
        "pty"
    } else if o.pipes {
        "pipes"
    } else {
        "socket"
    };
    notice!("forking off child, using {how} for {}", mode.words());
    let err = |e: io::Error| Fail::Error(format!("{}: {}", a.name(), text(&e)));
    let mut ep;
    let mut slave = None;
    if o.pty {
        let (master, name) = sys::open_pty().map_err(err)?;
        let s = sys::open_slave(&name).map_err(err)?;
        sys::set_tty(s.as_raw_fd(), o.raw, o.echo).map_err(err)?;
        cmd.stdin(s.try_clone().map_err(err)?);
        cmd.stdout(s.try_clone().map_err(err)?);
        if o.stderr {
            cmd.stderr(s.try_clone().map_err(err)?);
        }
        slave = Some(s);
        ep = Endpoint::same(File::from(master), true, mode).map_err(err)?;
    } else if o.pipes {
        let (in_r, in_w) = sys::pipe().map_err(err)?;
        let (out_r, out_w) = sys::pipe().map_err(err)?;
        cmd.stdin(in_r);
        if o.stderr {
            cmd.stderr(out_w.try_clone().map_err(err)?);
        }
        cmd.stdout(out_w);
        ep = Endpoint::fds(Some(out_r), Some(in_w), mode);
    } else {
        let (ours, theirs) = UnixStream::pair().map_err(err)?;
        cmd.stdin(Stdio::from(OwnedFd::from(theirs.try_clone().map_err(err)?)));
        if o.stderr {
            cmd.stderr(Stdio::from(OwnedFd::from(theirs.try_clone().map_err(err)?)));
        }
        cmd.stdout(Stdio::from(OwnedFd::from(theirs)));
        ep = Endpoint::socket(ours.into(), mode).map_err(err)?;
    }
    if o.setsid || o.ctty {
        let ctty = o.ctty && o.pty;
        // SAFETY: session() makes only async-signal-safe calls.
        unsafe {
            cmd.pre_exec(move || sys::session(ctty));
        }
    }
    let child = cmd.spawn().map_err(err)?;
    // Drop the parent's copies so the child's exit gives EOF.
    drop(cmd);
    drop(slave);
    notice!("forked off child process {}", child.id());
    ep.child = Some(child);
    Ok(ep)
}

fn tcp_connect(
    a: &Address,
    host: &str,
    p: &str,
    fam: Family,
    ctx: &Ctx,
) -> Result<TcpStream, Fail> {
    let o = &a.opts;
    let addrs = resolve(host, p, fam, ctx.ip, "tcp")?;
    let mut last = None;
    for sa in addrs {
        notice!("opening connection to {}", af(&sa));
        let s = Socket::new(domain(&sa), Type::STREAM, Some(Protocol::TCP))
            .map_err(|e| format!("socket(): {}", text(&e)))?;
        if let Some(b) = &o.bind {
            let local = bind_addr(b, fam, ctx.ip, "tcp")?;
            s.bind(&local.into())
                .map_err(|e| format!("bind({}): {}", af(&local), text(&e)))?;
        }
        let r = match o.connect_timeout {
            Some(t) => s.connect_timeout(&sa.into(), Duration::from_secs_f64(t.max(0.001))),
            None => s.connect(&sa.into()),
        };
        match r {
            Ok(()) => {
                if let Some(local) = s.local_addr().ok().and_then(|l| l.as_socket()) {
                    notice!("successfully connected from local address {}", af(&local));
                }
                if o.nodelay {
                    let _ = s.set_tcp_nodelay(true);
                }
                return Ok(s.into());
            }
            Err(e) => {
                if let Some(f) = interrupted(&e) {
                    return Err(f);
                }
                warning!("connect({}): {}", af(&sa), text(&e));
                last = Some(e);
            }
        }
    }
    let e = last.map(|e| text(&e)).unwrap_or_default();
    Err(Fail::Error(format!("{}: {e}", a.name())))
}

/// Listens and accepts one TCP connection (or, with fork, one per child).
/// Returns the connection and whether this is a forked child.
fn tcp_accept(a: &Address, p: &str, fam: Family, ctx: &Ctx) -> Result<(TcpStream, bool), Fail> {
    let o = &a.opts;
    let sa = listen_addr(p, fam, ctx.ip, o.bind.as_deref(), "tcp")?;
    let s = Socket::new(domain(&sa), Type::STREAM, Some(Protocol::TCP))
        .map_err(|e| format!("socket(): {}", text(&e)))?;
    // socat 1.8 sets SO_REUSEADDR on TCP listeners unless told otherwise.
    if o.reuseaddr.unwrap_or(true) {
        let _ = s.set_reuse_address(true);
    }
    s.bind(&sa.into())
        .map_err(|e| format!("bind({}): {}", af(&sa), text(&e)))?;
    s.listen(o.backlog.unwrap_or(5))
        .map_err(|e| format!("listen(): {}", text(&e)))?;
    let bound = s
        .local_addr()
        .ok()
        .and_then(|l| l.as_socket())
        .unwrap_or(sa);
    notice!("listening on {}", af(&bound));
    let listener: std::net::TcpListener = s.into();
    let (conn, child) = accept_loop(listener.as_raw_fd(), o.fork, || {
        let (c, peer) = listener.accept()?;
        let local = c.local_addr()?;
        Ok((c, format!("{} on {}", af(&peer), af(&local))))
    })?;
    drop(listener);
    if o.nodelay {
        let _ = conn.set_nodelay(true);
    }
    Ok((conn, child))
}

fn open_tls_client(a: &Address, ctx: &Ctx, mode: Mode) -> Result<Endpoint, Fail> {
    let (cfg, name) =
        tls::client(&a.opts, &a.params[0]).map_err(|e| format!("{}: {e}", a.name()))?;
    let sock = tcp_connect(a, &a.params[0], &a.params[1], Family::Any, ctx)?;
    let conn = ClientConnection::new(cfg, name).map_err(|e| format!("{}: {e}", a.name()))?;
    tls_endpoint(sock, conn.into(), mode, "SSL_connect")
}

fn open_tls_server(a: &Address, ctx: &Ctx, mode: Mode) -> Result<Endpoint, Fail> {
    let cfg = tls::server(&a.opts).map_err(|e| format!("{}: {e}", a.name()))?;
    let (sock, _) = tcp_accept(a, &a.params[0], Family::Any, ctx)?;
    let conn = ServerConnection::new(cfg).map_err(|e| format!("{}: {e}", a.name()))?;
    tls_endpoint(sock, conn.into(), mode, "SSL_accept")
}

fn tls_endpoint(
    sock: TcpStream,
    conn: Connection,
    mode: Mode,
    call: &str,
) -> Result<Endpoint, Fail> {
    let mut t = TlsIo { sock, conn };
    if let Err(e) = t.handshake() {
        if let Some(f) = interrupted(&e) {
            return Err(f);
        }
        return Err(Fail::Error(format!("{call}(): {}", text(&e))));
    }
    if let Some(suite) = t.conn.negotiated_cipher_suite() {
        notice!("SSL connection using {:?}", suite.suite());
    }
    Ok(Endpoint::new(Io::Tls(Box::new(t)), mode))
}

fn unix_addr(a: &Address) -> Result<unix::SocketAddr, Fail> {
    let name = &a.params[0];
    let r = match a.ty {
        Ty::AbstractConnect | Ty::AbstractListen | Ty::AbstractClient => {
            unix::SocketAddr::from_abstract_name(name.as_bytes())
        }
        _ => unix::SocketAddr::from_pathname(name),
    };
    r.map_err(|e| Fail::Error(format!("{}: {}", a.name(), text(&e))))
}

fn unix_connect(a: &Address) -> Result<UnixStream, Fail> {
    UnixStream::connect_addr(&unix_addr(a)?)
        .map_err(|e| Fail::Error(format!("{}: {}", a.name(), text(&e))))
}

/// Connects to a stream socket, or a datagram socket if the peer is one.
fn unix_client(a: &Address, mode: Mode) -> Result<Endpoint, Fail> {
    notice!("opening connection to {}", a.name());
    let addr = unix_addr(a)?;
    match UnixStream::connect_addr(&addr) {
        Ok(s) => Ok(Endpoint::socket(s.into(), mode).map_err(|e| e.to_string())?),
        Err(e) if e.raw_os_error() == Some(libc::EPROTOTYPE) => {
            let d = UnixDatagram::unbound().map_err(|e| e.to_string())?;
            d.connect_addr(&addr)
                .map_err(|e| format!("{}: {}", a.name(), text(&e)))?;
            Ok(Endpoint::socket(d.into(), mode).map_err(|e| e.to_string())?)
        }
        Err(e) => Err(Fail::Error(format!("{}: {}", a.name(), text(&e)))),
    }
}

fn unix_accept(a: &Address, mode: Mode) -> Result<Endpoint, Fail> {
    let o = &a.opts;
    let path = (a.ty == Ty::UnixListen).then(|| PathBuf::from(&a.params[0]));
    if let Some(p) = &path
        && o.unlink_early
    {
        let _ = fs::remove_file(p);
    }
    let shown = match &path {
        Some(_) => format!("AF=1 \"{}\"", a.params[0]),
        None => format!("AF=1 \"\\0{}\"", a.params[0]),
    };
    let listener = UnixListener::bind_addr(&unix_addr(a)?)
        .map_err(|e| format!("bind({shown}): {}", text(&e)))?;
    // Removes the socket file when this process is done with it.
    let mut guard = Unlink(path.filter(|_| o.unlink_close.unwrap_or(true)));
    if let (Some(m), Some(p)) = (o.mode, &guard.0) {
        let _ = fs::set_permissions(p, fs::Permissions::from_mode(m));
    }
    notice!("listening on {shown}");
    let (conn, child) = accept_loop(listener.as_raw_fd(), o.fork, || {
        let (c, _) = listener.accept()?;
        Ok((c, shown.clone()))
    })?;
    drop(listener);
    let mut ep = Endpoint::socket(conn.into(), mode).map_err(|e| e.to_string())?;
    if let Some(p) = guard.0.take()
        && !child
    {
        ep.unlink.push(p);
    }
    Ok(ep)
}

/// Removes a path when dropped, unless taken.
struct Unlink(Option<PathBuf>);

impl Drop for Unlink {
    fn drop(&mut self) {
        if let Some(p) = &self.0 {
            let _ = fs::remove_file(p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn services() {
        let t = "# comment\nhttp\t\t80/tcp\t\twww # WWW\nntp 123/udp\nbad line\nx y/z\n";
        assert_eq!(service(t, "http", "tcp"), Some(80));
        assert_eq!(service(t, "www", "tcp"), Some(80));
        assert_eq!(service(t, "http", "udp"), None);
        assert_eq!(service(t, "ntp", "udp"), Some(123));
        assert_eq!(port("8080", "tcp"), Ok(8080));
        assert!(port("no-such-service-here", "tcp").is_err());
    }

    #[test]
    fn socket_names() {
        let v4: SocketAddr = "127.0.0.1:80".parse().unwrap();
        let v6: SocketAddr = "[::1]:80".parse().unwrap();
        assert_eq!(af(&v4), "AF=2 127.0.0.1:80");
        assert_eq!(af(&v6), "AF=10 [::1]:80");
    }

    #[test]
    fn error_text() {
        let e = io::Error::from_raw_os_error(libc::ECONNREFUSED);
        assert_eq!(text(&e), "Connection refused");
        let e = io::Error::other("plain");
        assert_eq!(text(&e), "plain");
    }

    #[test]
    fn resolving() {
        let l = resolve("127.0.0.1", "80", Family::Any, Ip::V4, "tcp").unwrap();
        assert_eq!(l[0], "127.0.0.1:80".parse().unwrap());
        let l = resolve("[::1]", "80", Family::V6, Ip::V4, "tcp").unwrap();
        assert!(l[0].is_ipv6());
        assert!(resolve("127.0.0.1", "80", Family::V6, Ip::V4, "tcp").is_err());
        let l = resolve("localhost", "1", Family::Any, Ip::V6, "tcp").unwrap();
        assert!(!l.is_empty());
    }

    #[test]
    fn listen_addresses() {
        let a = listen_addr("1", Family::Any, Ip::V4, None, "tcp").unwrap();
        assert_eq!(a, "0.0.0.0:1".parse().unwrap());
        let a = listen_addr("1", Family::Any, Ip::V6, None, "tcp").unwrap();
        assert_eq!(a, "[::]:1".parse().unwrap());
        let a = listen_addr("1", Family::V6, Ip::V4, None, "tcp").unwrap();
        assert!(a.is_ipv6());
        let a = listen_addr("2", Family::Any, Ip::V4, Some("127.0.0.1"), "tcp").unwrap();
        assert_eq!(a, "127.0.0.1:2".parse().unwrap());
        let a = listen_addr("2", Family::Any, Ip::V4, Some("127.0.0.1:9"), "tcp").unwrap();
        assert_eq!(a, "127.0.0.1:2".parse().unwrap());
        let a = listen_addr("2", Family::V6, Ip::V4, Some("[::1]"), "tcp").unwrap();
        assert_eq!(a, "[::1]:2".parse().unwrap());
    }

    #[test]
    fn bind_addresses() {
        let b = bind_addr("127.0.0.1", Family::Any, Ip::V4, "tcp").unwrap();
        assert_eq!(b, "127.0.0.1:0".parse().unwrap());
        let b = bind_addr("127.0.0.1:5000", Family::Any, Ip::V4, "tcp").unwrap();
        assert_eq!(b, "127.0.0.1:5000".parse().unwrap());
        let b = bind_addr("[::1]", Family::Any, Ip::V4, "tcp").unwrap();
        assert_eq!(b, "[::1]:0".parse().unwrap());
        let b = bind_addr("localhost:7", Family::V4, Ip::V4, "tcp").unwrap();
        assert_eq!(b.port(), 7);
        let b = bind_addr("localhost", Family::V4, Ip::V4, "tcp").unwrap();
        assert_eq!(b.port(), 0);
    }

    #[test]
    fn modes() {
        assert!(Mode::Both.reads() && Mode::Both.writes());
        assert!(!Mode::Read.writes() && !Mode::Write.reads());
        assert_eq!(Mode::Read.words(), "reading");
    }

    #[test]
    fn unnamed_pipe_echoes() {
        let a = crate::address::parse("PIPE").unwrap();
        let mut ep = open(&a, Mode::Both, &Ctx { ip: Ip::V4 }).unwrap();
        ep.write_all(b"abc").unwrap();
        let mut buf = [0u8; 8];
        assert_eq!(ep.read(&mut buf, true).unwrap(), Got::Data(3));
        ep.shutdown_write();
        assert_eq!(ep.read(&mut buf, true).unwrap(), Got::Eof);
        assert!(ep.write_all(b"x").is_err());
        assert_eq!(ep.write_fd(), -1);
        assert_eq!(ep.finish(), None);
        assert_eq!(ep.read_fd(), -1);
        assert_eq!(ep.read(&mut buf, true).unwrap(), Got::Eof);
    }
}
