//! The transfer loop: moves data both ways until EOF, with socat's
//! half-close rules.
//!
//! When one side reports EOF, the sending side of the other address is
//! shut down (shutdown for sockets, close for pipes), and the loop goes on
//! for the other direction for at most the -t timeout. -T ends the loop
//! after that long without data.

use std::io::{self, Write};
use std::time::{Duration, Instant};

use crate::dump::{Dir, Dumper};
use crate::endpoint::{Endpoint, Fail, Got, text};
use crate::opts::{Flow, Opts};
use crate::{log, notice, sys};

fn pick(eps: &mut [Endpoint; 2], d: usize) -> (&mut Endpoint, &mut Endpoint) {
    let (a, b) = eps.split_at_mut(1);
    if d == 0 {
        (&mut a[0], &mut b[0])
    } else {
        (&mut b[0], &mut a[0])
    }
}

/// Runs the loop until both directions are done or a timeout ends it.
pub fn transfer(eps: &mut [Endpoint; 2], o: &Opts) -> Result<(), Fail> {
    let mut active = [
        o.flow != Flow::RightToLeft && eps[0].readable && eps[1].writable,
        o.flow != Flow::LeftToRight && eps[1].readable && eps[0].writable,
    ];
    if !active[0] && !active[1] {
        return Err(Fail::Error(
            "no direction left to transfer data in".to_string(),
        ));
    }
    let (a, b) = (eps[0].shown_fds(), eps[1].shown_fds());
    notice!(
        "starting data transfer loop with FDs [{},{}] and [{},{}]",
        a.0,
        a.1,
        b.0,
        b.1
    );
    let mut buf = vec![0u8; o.bufsize];
    let mut dumper = Dumper::new(o.text_dump, o.hex_dump);
    let mut closing: Option<Instant> = None;
    let mut last = Instant::now();
    loop {
        if !active[0] && !active[1] {
            return Ok(());
        }
        let now = Instant::now();
        if closing.is_some_and(|c| now >= c) {
            return Ok(());
        }
        let dirs: Vec<usize> = (0..2).filter(|&d| active[d]).collect();
        let fds: Vec<i32> = dirs.iter().map(|&d| eps[d].read_fd()).collect();
        let pending = dirs.iter().any(|&d| eps[d].pending);
        let mut timeout: Option<Duration> = None;
        if let Some(c) = closing {
            timeout = Some(c - now);
        }
        if let Some(t) = o.idle_timeout {
            let left = t.saturating_sub(now - last);
            timeout = Some(timeout.map_or(left, |x| x.min(left)));
        }
        if pending {
            timeout = Some(Duration::ZERO);
        }
        let ready = match sys::poll(&fds, timeout) {
            Ok(r) => r,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {
                if let Some(s) = sys::stop_signal() {
                    return Err(Fail::Signal(s));
                }
                continue;
            }
            Err(e) => return Err(Fail::Error(format!("poll(): {}", text(&e)))),
        };
        let mut moved = false;
        for (i, &d) in dirs.iter().enumerate() {
            let readable = ready.readable(i);
            let (src, dst) = pick(eps, d);
            if !readable && !src.pending {
                continue;
            }
            let fd = src.shown_fds().0;
            match src.read(&mut buf, readable) {
                Ok(Got::Data(n)) => {
                    moved = true;
                    if dumper.active() {
                        let (stamp, micros) = log::now();
                        let dir = if d == 0 { Dir::Right } else { Dir::Left };
                        let text = dumper.block(dir, &buf[..n], &stamp, micros);
                        let _ = io::stderr().write_all(text.as_bytes());
                    }
                    if let Err(e) = dst.write_all(&buf[..n]) {
                        return Err(Fail::Error(format!(
                            "write({}, {n}): {}",
                            dst.shown_fds().1,
                            text(&e)
                        )));
                    }
                }
                Ok(Got::Eof) => {
                    moved = true;
                    notice!("socket {} (fd {fd}) is at EOF", d + 1);
                    active[d] = false;
                    dst.shutdown_write();
                    if active[1 - d] && closing.is_none() {
                        closing = Some(Instant::now() + o.close_timeout);
                    }
                }
                Ok(Got::Nothing) => {}
                Err(e) => {
                    return Err(Fail::Error(format!(
                        "read({fd}, {}): {}",
                        buf.len(),
                        text(&e)
                    )));
                }
            }
        }
        if moved {
            last = Instant::now();
        } else if o.idle_timeout.is_some_and(|t| last.elapsed() >= t) {
            notice!("inactivity timeout triggered");
            return Ok(());
        }
    }
}
