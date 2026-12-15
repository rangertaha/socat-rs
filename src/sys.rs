//! Thin wrappers around the libc calls std does not cover: poll, ptys,
//! termios, fork and signals.

use std::ffi::CStr;
use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::Duration;

fn cvt(r: libc::c_int) -> io::Result<libc::c_int> {
    if r < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(r)
    }
}

/// Signal that asked the process to stop, or 0.
static STOP: AtomicI32 = AtomicI32::new(0);

extern "C" fn on_signal(sig: libc::c_int) {
    STOP.store(sig, Ordering::SeqCst);
}

/// Catches SIGINT, SIGTERM and SIGHUP without restarting system calls, so
/// blocking calls return EINTR and the process can clean up (remove socket
/// files and pty links) before it exits.
pub fn catch_signals() {
    for sig in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
        // SAFETY: the handler only stores to an atomic.
        unsafe {
            let mut sa: libc::sigaction = std::mem::zeroed();
            sa.sa_sigaction = on_signal as *const () as libc::sighandler_t;
            libc::sigemptyset(&mut sa.sa_mask);
            sa.sa_flags = 0;
            libc::sigaction(sig, &sa, std::ptr::null_mut());
        }
    }
}

/// The signal that asked the process to stop, if any.
pub fn stop_signal() -> Option<i32> {
    match STOP.load(Ordering::SeqCst) {
        0 => None,
        s => Some(s),
    }
}

/// Lets the kernel reap children (fork mode parent), or restores the
/// default so children can be waited for.
pub fn reap_children(auto: bool) {
    let h = if auto { libc::SIG_IGN } else { libc::SIG_DFL };
    // SAFETY: setting a disposition, no handler code runs.
    unsafe { libc::signal(libc::SIGCHLD, h) };
}

/// Readiness of the descriptors passed to `poll`.
pub struct Ready {
    pub fds: Vec<libc::pollfd>,
}

impl Ready {
    pub fn readable(&self, i: usize) -> bool {
        self.fds[i].revents & (libc::POLLIN | libc::POLLHUP | libc::POLLERR | libc::POLLNVAL) != 0
    }
}

/// Waits until one of `fds` is readable or `timeout` passes (`None`: no
/// limit). Returns EINTR as an error.
pub fn poll(fds: &[RawFd], timeout: Option<Duration>) -> io::Result<Ready> {
    let mut p: Vec<libc::pollfd> = fds
        .iter()
        .map(|&fd| libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        })
        .collect();
    let ms = match timeout {
        None => -1,
        Some(d) => d.as_millis().min(i32::MAX as u128) as i32,
    };
    // SAFETY: p is a valid array of p.len() pollfds.
    cvt(unsafe { libc::poll(p.as_mut_ptr(), p.len() as libc::nfds_t, ms) })?;
    Ok(Ready { fds: p })
}

/// Blocks until `fd` is readable; EINTR comes back as an error so signals
/// stop the wait.
pub fn wait_readable(fd: RawFd) -> io::Result<()> {
    poll(&[fd], None).map(|_| ())
}

/// A new pseudo terminal: the master and the slave's name.
pub fn open_pty() -> io::Result<(OwnedFd, String)> {
    // SAFETY: plain libc calls on a descriptor we own.
    unsafe {
        let fd = cvt(libc::posix_openpt(
            libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC,
        ))?;
        let master = OwnedFd::from_raw_fd(fd);
        cvt(libc::grantpt(fd))?;
        cvt(libc::unlockpt(fd))?;
        let mut buf = [0 as libc::c_char; 128];
        let r = libc::ptsname_r(fd, buf.as_mut_ptr(), buf.len());
        if r != 0 {
            return Err(io::Error::from_raw_os_error(r));
        }
        let name = CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned();
        Ok((master, name))
    }
}

/// Opens the slave side of a pty without making it the controlling tty.
pub fn open_slave(name: &str) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NOCTTY)
        .open(name)
}

/// Applies the `raw` and `echo` options to a terminal.
pub fn set_tty(fd: RawFd, raw: bool, echo: Option<bool>) -> io::Result<()> {
    if !raw && echo.is_none() {
        return Ok(());
    }
    // SAFETY: tcgetattr fills the termios passed in.
    unsafe {
        let mut t: libc::termios = std::mem::zeroed();
        cvt(libc::tcgetattr(fd, &mut t))?;
        if raw {
            libc::cfmakeraw(&mut t);
        }
        match echo {
            Some(true) => t.c_lflag |= libc::ECHO,
            Some(false) => t.c_lflag &= !libc::ECHO,
            None => {}
        }
        cvt(libc::tcsetattr(fd, libc::TCSANOW, &t))?;
    }
    Ok(())
}

/// Whether `fd` is a socket.
pub fn is_socket(fd: RawFd) -> bool {
    // SAFETY: fstat writes only to st.
    unsafe {
        let mut st: libc::stat = std::mem::zeroed();
        libc::fstat(fd, &mut st) == 0 && (st.st_mode & libc::S_IFMT) == libc::S_IFSOCK
    }
}

/// Shuts down the sending side of a socket.
pub fn shutdown_write(fd: RawFd) -> io::Result<()> {
    // SAFETY: shutdown on a descriptor we hold.
    cvt(unsafe { libc::shutdown(fd, libc::SHUT_WR) }).map(|_| ())
}

/// Result of `fork`.
pub enum Forked {
    Parent(libc::pid_t),
    Child,
}

/// Forks the process. The program is single-threaded when this is called.
pub fn fork() -> io::Result<Forked> {
    // SAFETY: no other threads exist, so the child may run arbitrary code.
    match cvt(unsafe { libc::fork() })? {
        0 => Ok(Forked::Child),
        pid => Ok(Forked::Parent(pid)),
    }
}

/// An unnamed pipe: (read end, write end).
pub fn pipe() -> io::Result<(File, File)> {
    let mut fds = [0; 2];
    // SAFETY: pipe2 fills the two descriptors.
    cvt(unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) })?;
    // SAFETY: both descriptors are new and owned here.
    Ok(unsafe { (File::from_raw_fd(fds[0]), File::from_raw_fd(fds[1])) })
}

/// Creates a named pipe.
pub fn mkfifo(path: &str, mode: u32) -> io::Result<()> {
    let c =
        std::ffi::CString::new(path).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    // SAFETY: c is a valid C string.
    cvt(unsafe { libc::mkfifo(c.as_ptr(), mode as libc::mode_t) }).map(|_| ())
}

/// Makes the calling process a session leader and, with `ctty`, takes
/// stdin (a pty slave) as its controlling terminal. Runs in the child
/// between fork and exec.
pub fn session(ctty: bool) -> io::Result<()> {
    // SAFETY: async-signal-safe calls only.
    unsafe {
        cvt(libc::setsid())?;
        if ctty {
            cvt(libc::ioctl(0, libc::TIOCSCTTY as _, 0))?;
        }
    }
    Ok(())
}

pub fn raw(f: &impl AsRawFd) -> RawFd {
    f.as_raw_fd()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn pipe_and_poll() {
        let (mut r, mut w) = pipe().unwrap();
        let ready = poll(&[r.as_raw_fd()], Some(Duration::from_millis(1))).unwrap();
        assert!(!ready.readable(0));
        w.write_all(b"x").unwrap();
        let ready = poll(&[r.as_raw_fd()], Some(Duration::from_millis(100))).unwrap();
        assert!(ready.readable(0));
        let mut b = [0u8; 1];
        r.read_exact(&mut b).unwrap();
        assert!(!is_socket(r.as_raw_fd()));
        assert!(shutdown_write(w.as_raw_fd()).is_err());
    }

    #[test]
    fn pty_settings() {
        let (master, name) = open_pty().unwrap();
        assert!(name.starts_with("/dev/pts/"));
        let slave = open_slave(&name).unwrap();
        set_tty(slave.as_raw_fd(), true, Some(false)).unwrap();
        set_tty(slave.as_raw_fd(), false, Some(true)).unwrap();
        set_tty(slave.as_raw_fd(), false, None).unwrap();
        assert!(set_tty(raw(&master), true, None).is_ok());
    }

    #[test]
    fn fifo_errors() {
        assert!(mkfifo("/nonexistent-dir/fifo", 0o600).is_err());
        assert!(mkfifo("a\0b", 0o600).is_err());
    }

    #[test]
    fn no_signal_yet() {
        assert_eq!(stop_signal(), None);
    }
}
