//! socat's command line: `socat-rs [options] <address> <address>`.
//!
//! socat's options take attached values (`-t0.5`, `-lffile`, `-d4`) and
//! repeat (`-d -d`), which clap does not parse, so they are parsed here and
//! `cli` only describes them.

use std::time::Duration;

use crate::log::Level;

/// Which ways data flows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    Both,
    /// -u: left address to right address only.
    LeftToRight,
    /// -U: right address to left address only.
    RightToLeft,
}

/// IP version for addresses that do not name one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ip {
    V4,
    V6,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Opts {
    pub level: Level,
    pub log_file: Option<String>,
    pub text_dump: bool,
    pub hex_dump: bool,
    pub flow: Flow,
    /// -t: how long to wait for the other direction after EOF.
    pub close_timeout: Duration,
    /// -T: total inactivity timeout.
    pub idle_timeout: Option<Duration>,
    pub bufsize: usize,
    pub ip: Ip,
    pub help: bool,
    pub version: bool,
    pub man: bool,
    pub completions: Option<String>,
    pub addresses: Vec<String>,
}

impl Default for Opts {
    fn default() -> Self {
        Opts {
            level: Level::Warn,
            log_file: None,
            text_dump: false,
            hex_dump: false,
            flow: Flow::Both,
            close_timeout: Duration::from_millis(500),
            idle_timeout: None,
            bufsize: 8192,
            ip: Ip::V4,
            help: false,
            version: false,
            man: false,
            completions: None,
            addresses: Vec::new(),
        }
    }
}

/// socat options that are recognised but not implemented here.
const UNSUPPORTED: &[&str] = &[
    "-D",
    "-ly",
    "-lm",
    "-lp",
    "-lu",
    "-lh",
    "-r",
    "-R",
    "-s",
    "-S",
    "-g",
    "-L",
    "-W",
    "-0",
    "--experimental",
    "--statistics",
];

const HINT: &str = "; use option \"-h\" for help";

fn timeval(opt: &str, v: &str) -> Result<f64, String> {
    v.parse::<f64>()
        .ok()
        .filter(|s| s.is_finite())
        .ok_or_else(|| format!("option {opt}: not a number of seconds: \"{v}\"{HINT}"))
}

impl Opts {
    pub fn parse(args: &[String]) -> Result<Opts, String> {
        let mut o = Opts::default();
        let mut debug = 0u32;
        let mut debug_level: Option<Level> = None;
        let mut i = 0;
        // Value attached to an option (`-t0.5`) or the next argument.
        let value = |i: &mut usize, arg: &str, opt: &str| -> Result<String, String> {
            let rest = &arg[opt.len()..];
            if !rest.is_empty() {
                return Ok(rest.to_string());
            }
            *i += 1;
            args.get(*i)
                .cloned()
                .ok_or_else(|| format!("option {opt} requires an argument{HINT}"))
        };
        while i < args.len() {
            let arg = args[i].as_str();
            if arg == "--" {
                i += 1;
                break;
            }
            if !arg.starts_with('-') || arg == "-" {
                break;
            }
            match arg {
                "-h" | "-hh" | "-hhh" | "-?" | "-??" | "-???" | "--help" => o.help = true,
                "-V" | "--version" => o.version = true,
                "--man" => o.man = true,
                "--completions" => o.completions = Some(value(&mut i, arg, arg)?),
                "-v" => o.text_dump = true,
                "-x" => o.hex_dump = true,
                "-u" => o.flow = Flow::LeftToRight,
                "-U" => o.flow = Flow::RightToLeft,
                "-4" => o.ip = Ip::V4,
                "-6" => o.ip = Ip::V6,
                "-ls" => o.log_file = None,
                a if a.starts_with("-d") => {
                    let rest = &a[2..];
                    if rest.chars().all(|c| c == 'd') {
                        debug += 1 + rest.len() as u32;
                    } else {
                        debug_level = Some(match rest {
                            "0" => Level::Error,
                            "1" => Level::Warn,
                            "2" => Level::Notice,
                            "3" => Level::Info,
                            "4" => Level::Debug,
                            _ => return Err(format!("unknown option \"{a}\"{HINT}")),
                        });
                    }
                }
                a if a.starts_with("-lf") => o.log_file = Some(value(&mut i, a, "-lf")?),
                a if a.starts_with("-t") => {
                    let v = value(&mut i, a, "-t")?;
                    let s = timeval("-t", &v)?;
                    o.close_timeout = Duration::from_secs_f64(s.max(0.0));
                }
                a if a.starts_with("-T") => {
                    let v = value(&mut i, a, "-T")?;
                    let s = timeval("-T", &v)?;
                    // Since socat 1.8.0.1, values below 0 mean no timeout.
                    o.idle_timeout = (s >= 0.0).then(|| Duration::from_secs_f64(s));
                }
                a if a.starts_with("-b") => {
                    let v = value(&mut i, a, "-b")?;
                    o.bufsize = v
                        .parse::<usize>()
                        .ok()
                        .filter(|n| *n > 0)
                        .ok_or_else(|| format!("option -b: not a size: \"{v}\"{HINT}"))?;
                }
                a if UNSUPPORTED
                    .iter()
                    .any(|u| a == *u || (u.len() == 3 && a.starts_with(u))) =>
                {
                    return Err(format!("option \"{a}\" is not supported yet{HINT}"));
                }
                a => return Err(format!("unknown option \"{a}\"{HINT}")),
            }
            i += 1;
        }
        o.addresses = args[i..].to_vec();
        o.level = match (debug_level, debug) {
            (Some(l), _) => l,
            (None, 0) => Level::Warn,
            (None, 1 | 2) => Level::Notice,
            (None, 3) => Level::Info,
            (None, _) => Level::Debug,
        };
        let info = o.help || o.version || o.man || o.completions.is_some();
        if !info && o.addresses.len() != 2 {
            return Err(format!(
                "exactly 2 addresses required (there are {}){HINT}",
                o.addresses.len()
            ));
        }
        Ok(o)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &[&str]) -> Result<Opts, String> {
        let v: Vec<String> = s.iter().map(|a| a.to_string()).collect();
        Opts::parse(&v)
    }

    #[test]
    fn defaults() {
        let o = parse(&["-", "-"]).unwrap();
        assert_eq!(o.level, Level::Warn);
        assert_eq!(o.flow, Flow::Both);
        assert_eq!(o.close_timeout, Duration::from_millis(500));
        assert_eq!(o.idle_timeout, None);
        assert_eq!(o.bufsize, 8192);
        assert_eq!(o.ip, Ip::V4);
        assert_eq!(o.addresses, ["-", "-"]);
    }

    #[test]
    fn debug_levels() {
        assert_eq!(parse(&["-d", "-", "-"]).unwrap().level, Level::Notice);
        assert_eq!(parse(&["-d", "-d", "-", "-"]).unwrap().level, Level::Notice);
        assert_eq!(parse(&["-ddd", "-", "-"]).unwrap().level, Level::Info);
        assert_eq!(
            parse(&["-dd", "-dd", "-", "-"]).unwrap().level,
            Level::Debug
        );
        assert_eq!(parse(&["-d0", "-", "-"]).unwrap().level, Level::Error);
        assert_eq!(parse(&["-d1", "-", "-"]).unwrap().level, Level::Warn);
        assert_eq!(parse(&["-d2", "-", "-"]).unwrap().level, Level::Notice);
        assert_eq!(parse(&["-d3", "-", "-"]).unwrap().level, Level::Info);
        assert_eq!(parse(&["-d4", "-", "-"]).unwrap().level, Level::Debug);
        assert!(parse(&["-d9", "-", "-"]).is_err());
    }

    #[test]
    fn values_attached_or_separate() {
        let o = parse(&["-t0.25", "-T", "3", "-b100", "-lf", "log", "-", "-"]).unwrap();
        assert_eq!(o.close_timeout, Duration::from_millis(250));
        assert_eq!(o.idle_timeout, Some(Duration::from_secs(3)));
        assert_eq!(o.bufsize, 100);
        assert_eq!(o.log_file.as_deref(), Some("log"));
        let o = parse(&["-t", "1", "-T-1", "-b", "7", "-lflog2", "-", "-"]).unwrap();
        assert_eq!(o.close_timeout, Duration::from_secs(1));
        assert_eq!(o.idle_timeout, None);
        assert_eq!(o.bufsize, 7);
        assert_eq!(o.log_file.as_deref(), Some("log2"));
        let o = parse(&["-lfx", "-ls", "-", "-"]).unwrap();
        assert_eq!(o.log_file, None);
    }

    #[test]
    fn flags() {
        let o = parse(&["-v", "-x", "-u", "-6", "-", "-"]).unwrap();
        assert!(o.text_dump && o.hex_dump);
        assert_eq!(o.flow, Flow::LeftToRight);
        assert_eq!(o.ip, Ip::V6);
        let o = parse(&["-U", "-4", "--", "-", "-"]).unwrap();
        assert_eq!(o.flow, Flow::RightToLeft);
        assert_eq!(o.ip, Ip::V4);
    }

    #[test]
    fn info_options_need_no_addresses() {
        assert!(parse(&["-h"]).unwrap().help);
        assert!(parse(&["-??"]).unwrap().help);
        assert!(parse(&["-V"]).unwrap().version);
        assert!(parse(&["--man"]).unwrap().man);
        assert_eq!(
            parse(&["--completions", "bash"])
                .unwrap()
                .completions
                .as_deref(),
            Some("bash")
        );
    }

    #[test]
    fn errors() {
        assert_eq!(
            parse(&[]).unwrap_err(),
            "exactly 2 addresses required (there are 0); use option \"-h\" for help"
        );
        assert_eq!(
            parse(&["-t"]).unwrap_err(),
            "option -t requires an argument; use option \"-h\" for help"
        );
        assert_eq!(
            parse(&["-Z", "-", "-"]).unwrap_err(),
            "unknown option \"-Z\"; use option \"-h\" for help"
        );
        assert!(
            parse(&["-D", "-", "-"])
                .unwrap_err()
                .contains("not supported yet")
        );
        assert!(
            parse(&["-lu", "-", "-"])
                .unwrap_err()
                .contains("not supported yet")
        );
        assert!(
            parse(&["-lpname", "-", "-"])
                .unwrap_err()
                .contains("not supported yet")
        );
        assert!(
            parse(&["-t", "x", "-", "-"])
                .unwrap_err()
                .contains("seconds")
        );
        assert!(parse(&["-b0", "-", "-"]).unwrap_err().contains("size"));
        assert!(parse(&["-", "-", "-"]).unwrap_err().contains("there are 3"));
    }
}
