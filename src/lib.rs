//! socat-rs: relays data between two addresses with socat's command line.

pub mod address;
pub mod cli;
pub mod dump;
pub mod endpoint;
pub mod log;
pub mod opts;
pub mod sys;
pub mod tls;
pub mod xfer;

use std::fs::OpenOptions;
use std::io::{self, Write};

use endpoint::{Ctx, Endpoint, Fail, Mode};
use opts::{Flow, Opts};

/// Exit status on errors.
pub const FAILED: i32 = 1;

/// Runs socat-rs with `args` (without the program name) and returns the
/// exit status.
pub fn run(args: &[String]) -> i32 {
    let o = match Opts::parse(args) {
        Ok(o) => o,
        Err(e) => {
            error!("{e}");
            return FAILED;
        }
    };
    if o.help {
        return finish(print(cli::help().as_bytes()));
    }
    if o.version {
        let v = format!("{} {}\n", log::PROG, env!("CARGO_PKG_VERSION"));
        return finish(print(v.as_bytes()));
    }
    if o.man {
        return finish(man_page().and_then(|p| print(&p)));
    }
    if let Some(shell) = &o.completions {
        let Ok(shell) = shell.parse::<clap_complete::Shell>() else {
            error!("unknown shell: {shell}");
            return FAILED;
        };
        let mut script = Vec::new();
        clap_complete::generate(shell, &mut cli::command(), log::PROG, &mut script);
        return finish(print(&script));
    }
    let file = match &o.log_file {
        Some(path) => match OpenOptions::new().create(true).append(true).open(path) {
            Ok(f) => Some(f),
            Err(e) => {
                error!("{path}: {}", endpoint::text(&e));
                return FAILED;
            }
        },
        None => None,
    };
    log::init(o.level, file);
    sys::catch_signals();
    match relay(&o) {
        Ok(status) => {
            notice!("exiting with status {status}");
            status
        }
        Err(Fail::Error(e)) => {
            error!("{e}");
            notice!("exit({FAILED})");
            FAILED
        }
        Err(Fail::Signal(s)) => {
            warning!("exiting on signal {s}");
            128 + s
        }
    }
}

fn relay(o: &Opts) -> Result<i32, Fail> {
    let first = address::parse(&o.addresses[0])?;
    let second = address::parse(&o.addresses[1])?;
    if second.opts.fork {
        return Err(Fail::Error(
            "option fork is only supported on the first address".to_string(),
        ));
    }
    let (m1, m2) = match o.flow {
        Flow::Both => (Mode::Both, Mode::Both),
        Flow::LeftToRight => (Mode::Read, Mode::Write),
        Flow::RightToLeft => (Mode::Write, Mode::Read),
    };
    let ctx = Ctx { ip: o.ip };
    let left = endpoint::open(&first, m1, &ctx)?;
    let right = endpoint::open(&second, m2, &ctx)?;
    let mut eps: [Endpoint; 2] = [left, right];
    let result = xfer::transfer(&mut eps, o);
    let mut status = 0;
    for ep in &mut eps {
        if let Some(w) = ep.finish() {
            warning!("{w}");
            status = FAILED;
        }
    }
    result.map(|()| status)
}

fn man_page() -> io::Result<Vec<u8>> {
    let man = clap_mangen::Man::new(cli::command());
    let mut page = Vec::new();
    man.render_title(&mut page)?;
    man.render_name_section(&mut page)?;
    man.render_synopsis_section(&mut page)?;
    man.render_description_section(&mut page)?;
    man.render_options_section(&mut page)?;
    page.extend_from_slice(b".SH ADDRESSES\n.nf\n");
    for line in cli::ADDRESSES.lines().skip(1) {
        page.extend_from_slice(format!("{}\n", roff(line)).as_bytes());
    }
    page.extend_from_slice(b".fi\n");
    for (title, text) in [
        ("LOGGING", cli::LOGGING),
        ("EXIT STATUS", cli::EXIT_STATUS),
        ("CAUTION", cli::CAUTION),
    ] {
        page.extend_from_slice(format!(".SH {title}\n.PP\n{}\n", roff(text)).as_bytes());
    }
    page.extend_from_slice(b".SH SEE ALSO\n.PP\nsocat(1)\n");
    man.render_version_section(&mut page)?;
    Ok(page)
}

/// Escapes backslashes, dashes (so options copy as typed), and dots and
/// quotes that would start a request.
fn roff(text: &str) -> String {
    let s = text.replace('\\', "\\e").replace('-', "\\-");
    if s.starts_with('.') || s.starts_with('\'') {
        format!("\\&{s}")
    } else {
        s
    }
}

fn print(bytes: &[u8]) -> io::Result<()> {
    let mut out = io::stdout().lock();
    match out.write_all(bytes).and_then(|()| out.flush()) {
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        r => r,
    }
}

fn finish(r: io::Result<()>) -> i32 {
    match r {
        Ok(()) => 0,
        Err(e) => {
            error!("{}", endpoint::text(&e));
            FAILED
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::log::Level;

    #[test]
    fn roff_escapes() {
        assert_eq!(roff("-a \\b"), "\\-a \\eb");
        assert_eq!(roff(".x"), "\\&.x");
        assert_eq!(roff("'x"), "\\&'x");
    }

    #[test]
    fn man_page_sections() {
        let p = String::from_utf8(man_page().unwrap()).unwrap();
        for s in [
            ".SH ADDRESSES",
            ".SH EXIT STATUS",
            ".SH CAUTION",
            "OPENSSL\\-LISTEN",
        ] {
            assert!(p.contains(s), "{s}");
        }
    }

    #[test]
    fn level_default() {
        assert!(Level::Warn > Level::Notice);
    }
}
