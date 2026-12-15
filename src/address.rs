//! Address specifications: `TYPE:param:param,option=value,option`.
//!
//! The keyword is case-insensitive. `-` is STDIO, and a keyword holding a
//! `/` is taken as a GOPEN file name. Brackets keep IPv6 addresses together
//! (`TCP6:[::1]:8080`), quotes and backslashes protect `:` and `,`.

use std::fmt;

/// IP version an address asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    /// Taken from the host name, or -4 / -6.
    Any,
    V4,
    V6,
}

/// The supported address types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ty {
    Stdio,
    Stdin,
    Stdout,
    Open,
    Create,
    Gopen,
    Exec,
    System,
    Pty,
    Pipe,
    Tcp(Family),
    TcpListen(Family),
    Udp(Family),
    UdpListen(Family),
    UdpSendto(Family),
    UdpRecvfrom(Family),
    UnixConnect,
    UnixListen,
    UnixClient,
    AbstractConnect,
    AbstractListen,
    AbstractClient,
    Openssl,
    OpensslListen,
}

use Family::{Any, V4, V6};

/// Keyword, type, parameter count and usage line.
const TYPES: &[(&str, Ty, usize, &str)] = &[
    ("STDIO", Ty::Stdio, 0, "STDIO"),
    ("STDIN", Ty::Stdin, 0, "STDIN"),
    ("STDOUT", Ty::Stdout, 0, "STDOUT"),
    ("OPEN", Ty::Open, 1, "OPEN:<filename>"),
    ("FILE", Ty::Open, 1, "FILE:<filename>"),
    ("CREATE", Ty::Create, 1, "CREATE:<filename>"),
    ("CREAT", Ty::Create, 1, "CREAT:<filename>"),
    ("GOPEN", Ty::Gopen, 1, "GOPEN:<filename>"),
    ("EXEC", Ty::Exec, 1, "EXEC:<command-line>"),
    ("SYSTEM", Ty::System, 1, "SYSTEM:<shell-command>"),
    ("PTY", Ty::Pty, 0, "PTY"),
    ("PIPE", Ty::Pipe, 0, "PIPE[:<filename>]"),
    ("TCP", Ty::Tcp(Any), 2, "TCP:<host>:<port>"),
    ("TCP-CONNECT", Ty::Tcp(Any), 2, "TCP-CONNECT:<host>:<port>"),
    ("TCP4", Ty::Tcp(V4), 2, "TCP4:<host>:<port>"),
    ("TCP4-CONNECT", Ty::Tcp(V4), 2, "TCP4-CONNECT:<host>:<port>"),
    ("TCP6", Ty::Tcp(V6), 2, "TCP6:<host>:<port>"),
    ("TCP6-CONNECT", Ty::Tcp(V6), 2, "TCP6-CONNECT:<host>:<port>"),
    ("TCP-LISTEN", Ty::TcpListen(Any), 1, "TCP-LISTEN:<port>"),
    ("TCP-L", Ty::TcpListen(Any), 1, "TCP-L:<port>"),
    ("TCP4-LISTEN", Ty::TcpListen(V4), 1, "TCP4-LISTEN:<port>"),
    ("TCP4-L", Ty::TcpListen(V4), 1, "TCP4-L:<port>"),
    ("TCP6-LISTEN", Ty::TcpListen(V6), 1, "TCP6-LISTEN:<port>"),
    ("TCP6-L", Ty::TcpListen(V6), 1, "TCP6-L:<port>"),
    ("UDP", Ty::Udp(Any), 2, "UDP:<host>:<port>"),
    ("UDP-CONNECT", Ty::Udp(Any), 2, "UDP-CONNECT:<host>:<port>"),
    ("UDP4", Ty::Udp(V4), 2, "UDP4:<host>:<port>"),
    ("UDP4-CONNECT", Ty::Udp(V4), 2, "UDP4-CONNECT:<host>:<port>"),
    ("UDP6", Ty::Udp(V6), 2, "UDP6:<host>:<port>"),
    ("UDP6-CONNECT", Ty::Udp(V6), 2, "UDP6-CONNECT:<host>:<port>"),
    ("UDP-LISTEN", Ty::UdpListen(Any), 1, "UDP-LISTEN:<port>"),
    ("UDP-L", Ty::UdpListen(Any), 1, "UDP-L:<port>"),
    ("UDP4-LISTEN", Ty::UdpListen(V4), 1, "UDP4-LISTEN:<port>"),
    ("UDP4-L", Ty::UdpListen(V4), 1, "UDP4-L:<port>"),
    ("UDP6-LISTEN", Ty::UdpListen(V6), 1, "UDP6-LISTEN:<port>"),
    ("UDP6-L", Ty::UdpListen(V6), 1, "UDP6-L:<port>"),
    (
        "UDP-SENDTO",
        Ty::UdpSendto(Any),
        2,
        "UDP-SENDTO:<host>:<port>",
    ),
    (
        "UDP4-SENDTO",
        Ty::UdpSendto(V4),
        2,
        "UDP4-SENDTO:<host>:<port>",
    ),
    (
        "UDP6-SENDTO",
        Ty::UdpSendto(V6),
        2,
        "UDP6-SENDTO:<host>:<port>",
    ),
    (
        "UDP-RECVFROM",
        Ty::UdpRecvfrom(Any),
        1,
        "UDP-RECVFROM:<port>",
    ),
    (
        "UDP4-RECVFROM",
        Ty::UdpRecvfrom(V4),
        1,
        "UDP4-RECVFROM:<port>",
    ),
    (
        "UDP6-RECVFROM",
        Ty::UdpRecvfrom(V6),
        1,
        "UDP6-RECVFROM:<port>",
    ),
    (
        "UNIX-CONNECT",
        Ty::UnixConnect,
        1,
        "UNIX-CONNECT:<filename>",
    ),
    ("UNIX-LISTEN", Ty::UnixListen, 1, "UNIX-LISTEN:<filename>"),
    ("UNIX-L", Ty::UnixListen, 1, "UNIX-L:<filename>"),
    ("UNIX-CLIENT", Ty::UnixClient, 1, "UNIX-CLIENT:<filename>"),
    ("UNIX", Ty::UnixClient, 1, "UNIX:<filename>"),
    ("LOCAL", Ty::UnixClient, 1, "LOCAL:<filename>"),
    (
        "ABSTRACT-CONNECT",
        Ty::AbstractConnect,
        1,
        "ABSTRACT-CONNECT:<string>",
    ),
    (
        "ABSTRACT-LISTEN",
        Ty::AbstractListen,
        1,
        "ABSTRACT-LISTEN:<string>",
    ),
    ("ABSTRACT-L", Ty::AbstractListen, 1, "ABSTRACT-L:<string>"),
    (
        "ABSTRACT-CLIENT",
        Ty::AbstractClient,
        1,
        "ABSTRACT-CLIENT:<string>",
    ),
    ("ABSTRACT", Ty::AbstractClient, 1, "ABSTRACT:<string>"),
    ("OPENSSL", Ty::Openssl, 2, "OPENSSL:<host>:<port>"),
    (
        "OPENSSL-CONNECT",
        Ty::Openssl,
        2,
        "OPENSSL-CONNECT:<host>:<port>",
    ),
    ("SSL", Ty::Openssl, 2, "SSL:<host>:<port>"),
    (
        "OPENSSL-LISTEN",
        Ty::OpensslListen,
        1,
        "OPENSSL-LISTEN:<port>",
    ),
    ("SSL-L", Ty::OpensslListen, 1, "SSL-L:<port>"),
];

/// socat address types that are recognised but not implemented here.
const UNSUPPORTED_TYPES: &[&str] = &[
    "FD",
    "STDERR",
    "SHELL",
    "READLINE",
    "TUN",
    "INTERFACE",
    "SOCKETPAIR",
    "PROXY",
    "PROXY-CONNECT",
    "UNIX-SENDTO",
    "UNIX-RECVFROM",
    "UNIX-RECV",
    "ABSTRACT-SENDTO",
    "ABSTRACT-RECVFROM",
    "ABSTRACT-RECV",
    "UDP-DATAGRAM",
    "UDP4-DATAGRAM",
    "UDP6-DATAGRAM",
    "UDP-RECV",
    "UDP4-RECV",
    "UDP6-RECV",
    "NAMEDPIPE",
    "ACCEPT-FD",
    "SHELL",
];

/// Prefixes of socat address families that are not implemented here.
const UNSUPPORTED_PREFIXES: &[&str] = &[
    "IP-",
    "IP4-",
    "IP6-",
    "SCTP",
    "DCCP",
    "UDPLITE",
    "SOCKS",
    "VSOCK",
    "POSIXMQ",
    "SOCKET-",
    "OPENSSL-DTLS",
];

/// Address options implemented here, by canonical name.
const OPTIONS: &[&str] = &[
    "fork",
    "reuseaddr",
    "bind",
    "backlog",
    "connect-timeout",
    "nodelay",
    "creat",
    "excl",
    "trunc",
    "append",
    "mode",
    "unlink-early",
    "unlink-close",
    "pty",
    "pipes",
    "stderr",
    "setsid",
    "ctty",
    "raw",
    "echo",
    "link",
    "cert",
    "key",
    "cafile",
    "verify",
    "commonname",
    "snihost",
    "no-sni",
];

/// Other socat address options, reported as not supported yet.
const UNSUPPORTED_OPTIONS: &[&str] = &[
    "accept-timeout",
    "b0",
    "b115200",
    "b9600",
    "capath",
    "chroot",
    "cipher",
    "cloexec",
    "compress",
    "cool-write",
    "crlf",
    "crnl",
    "dhparams",
    "end-close",
    "escape",
    "fdin",
    "fdout",
    "flock",
    "forever",
    "group",
    "icanon",
    "ignoreeof",
    "interval",
    "ipv6only",
    "keepalive",
    "linger",
    "lock",
    "login",
    "max-children",
    "method",
    "min-proto-version",
    "mss",
    "netns",
    "nofork",
    "noatime",
    "nofollow",
    "nonblock",
    "path",
    "pf",
    "range",
    "rdonly",
    "rcvbuf",
    "readbytes",
    "retry",
    "sigint",
    "sigquit",
    "sndbuf",
    "so-bindtodevice",
    "sourceport",
    "su",
    "su-d",
    "tcpwrap",
    "tos",
    "ttl",
    "umask",
    "unlink",
    "unlink-late",
    "user",
    "wait-slave",
    "wronly",
];

/// Other spellings socat accepts for the options above.
const ALIASES: &[(&str, &str)] = &[
    ("perm", "mode"),
    ("create", "creat"),
    ("certificate", "cert"),
    ("openssl-certificate", "cert"),
    ("openssl-key", "key"),
    ("openssl-cafile", "cafile"),
    ("openssl-verify", "verify"),
    ("cn", "commonname"),
    ("openssl-commonname", "commonname"),
    ("openssl-snihost", "snihost"),
    ("openssl-no-sni", "no-sni"),
    ("nosni", "no-sni"),
    ("ptmx", "pty"),
    ("openpty", "pty"),
    ("so-reuseaddr", "reuseaddr"),
    ("o-creat", "creat"),
    ("o-excl", "excl"),
    ("o-trunc", "trunc"),
    ("o-append", "append"),
    ("tcp-nodelay", "nodelay"),
    ("sockname", "bind"),
    ("symbolic-link", "link"),
];

/// Options a type accepts.
fn accepted(ty: Ty) -> &'static [&'static str] {
    const FILE: &[&str] = &[
        "creat",
        "excl",
        "trunc",
        "append",
        "mode",
        "unlink-early",
        "unlink-close",
    ];
    const EXEC: &[&str] = &["pty", "pipes", "stderr", "setsid", "ctty", "raw", "echo"];
    const TCP: &[&str] = &["bind", "connect-timeout", "nodelay"];
    const TCPL: &[&str] = &["fork", "reuseaddr", "bind", "backlog", "nodelay"];
    const TLS: &[&str] = &[
        "bind",
        "connect-timeout",
        "nodelay",
        "cert",
        "key",
        "cafile",
        "verify",
        "commonname",
        "snihost",
        "no-sni",
    ];
    const TLSL: &[&str] = &[
        "fork",
        "reuseaddr",
        "bind",
        "backlog",
        "nodelay",
        "cert",
        "key",
        "cafile",
        "verify",
    ];
    match ty {
        Ty::Stdio | Ty::Stdin | Ty::Stdout => &[],
        Ty::Open | Ty::Create | Ty::Gopen => FILE,
        Ty::Exec | Ty::System => EXEC,
        Ty::Pty => &["link", "raw", "echo", "unlink-close"],
        Ty::Pipe => &["mode", "unlink-early", "unlink-close"],
        Ty::Tcp(_) => TCP,
        Ty::TcpListen(_) => TCPL,
        Ty::Udp(_) | Ty::UdpSendto(_) => &["bind"],
        Ty::UdpListen(_) | Ty::UdpRecvfrom(_) => &["bind", "reuseaddr"],
        Ty::UnixConnect | Ty::UnixClient | Ty::AbstractConnect | Ty::AbstractClient => &[],
        Ty::UnixListen => &["fork", "unlink-early", "unlink-close", "mode"],
        Ty::AbstractListen => &["fork"],
        Ty::Openssl => TLS,
        Ty::OpensslListen => TLSL,
    }
}

/// Options given with an address, after parsing.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Opts {
    pub fork: bool,
    /// `None`: the default (set on listeners).
    pub reuseaddr: Option<bool>,
    pub bind: Option<String>,
    pub backlog: Option<i32>,
    pub connect_timeout: Option<f64>,
    pub nodelay: bool,
    pub creat: bool,
    pub excl: bool,
    pub trunc: bool,
    pub append: bool,
    pub mode: Option<u32>,
    pub unlink_early: bool,
    pub unlink_close: Option<bool>,
    pub pty: bool,
    pub pipes: bool,
    pub stderr: bool,
    pub setsid: bool,
    pub ctty: bool,
    pub raw: bool,
    pub echo: Option<bool>,
    pub link: Option<String>,
    pub cert: Option<String>,
    pub key: Option<String>,
    pub cafile: Option<String>,
    pub verify: Option<bool>,
    pub commonname: Option<String>,
    pub snihost: Option<String>,
    pub no_sni: bool,
}

/// One parsed address.
#[derive(Debug, Clone, PartialEq)]
pub struct Address {
    pub ty: Ty,
    /// The keyword as given, upper-cased (`-` for STDIO).
    pub keyword: String,
    pub params: Vec<String>,
    pub opts: Opts,
}

impl Address {
    /// `TYPE:param:param`, without the options, as socat names an address
    /// in messages.
    pub fn name(&self) -> String {
        let mut s = self.keyword.clone();
        for p in &self.params {
            s.push(':');
            s.push_str(p);
        }
        s
    }

    /// The address listens and accepts connections or packets.
    pub fn is_listener(&self) -> bool {
        matches!(
            self.ty,
            Ty::TcpListen(_)
                | Ty::UdpListen(_)
                | Ty::UdpRecvfrom(_)
                | Ty::UnixListen
                | Ty::AbstractListen
                | Ty::OpensslListen
        )
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name())
    }
}

/// Splits `s` at any of `seps` outside quotes and brackets, removing quotes
/// and backslash escapes. Returns the pieces and the separator that ended
/// each one (`None` for the last).
fn split(s: &str, seps: &[char]) -> Result<Vec<(String, Option<char>)>, String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut depth = 0usize;
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) if c == '\\' => {
                if let Some(n) = chars.next() {
                    cur.push(n);
                }
            }
            Some(_) => cur.push(c),
            None => match c {
                '\\' => match chars.next() {
                    Some(n) => cur.push(n),
                    None => return Err(format!("trailing backslash in \"{s}\"")),
                },
                '"' | '\'' => quote = Some(c),
                '[' => {
                    depth += 1;
                    cur.push(c);
                }
                ']' if depth > 0 => {
                    depth -= 1;
                    cur.push(c);
                }
                c if depth == 0 && seps.contains(&c) => {
                    out.push((std::mem::take(&mut cur), Some(c)));
                }
                c => cur.push(c),
            },
        }
    }
    if quote.is_some() {
        return Err(format!("unterminated quote in \"{s}\""));
    }
    if depth > 0 {
        return Err(format!("unbalanced brackets in \"{s}\""));
    }
    out.push((cur, None));
    Ok(out)
}

fn lookup(keyword: &str) -> Option<(Ty, usize, &'static str)> {
    TYPES
        .iter()
        .find(|(k, ..)| *k == keyword)
        .map(|&(_, ty, n, usage)| (ty, n, usage))
}

fn unsupported_type(keyword: &str) -> bool {
    UNSUPPORTED_TYPES.contains(&keyword)
        || UNSUPPORTED_PREFIXES.iter().any(|p| keyword.starts_with(p))
}

/// Parses one address.
pub fn parse(text: &str) -> Result<Address, String> {
    if text.contains("!!") {
        return Err(format!("dual addresses (\"{text}\") are not supported yet"));
    }
    if text.is_empty() {
        return Err("empty address".to_string());
    }
    let pieces = split(text, &[':', ','])?;
    let (first, mut sep) = pieces[0].clone();
    let upper = first.to_ascii_uppercase();
    let mut params = Vec::new();
    let mut opts = Vec::new();
    for (piece, next) in pieces.into_iter().skip(1) {
        if sep == Some(':') && opts.is_empty() {
            params.push(piece);
        } else {
            opts.push(piece);
        }
        sep = next;
    }
    let (ty, keyword, nparams, usage) = if first == "-" {
        (Ty::Stdio, "-".to_string(), 0, "-")
    } else if let Some((ty, n, usage)) = lookup(&upper) {
        (ty, upper, n, usage)
    } else if unsupported_type(&upper)
        || (!upper.is_empty() && upper.bytes().all(|b| b.is_ascii_digit()))
    {
        let shown = if upper.bytes().all(|b| b.is_ascii_digit()) {
            "FD"
        } else {
            &upper
        };
        return Err(format!("address type \"{shown}\" is not supported yet"));
    } else if first.contains('/') {
        // A file name; socat opens it with GOPEN.
        let mut path = first.clone();
        for p in params.drain(..) {
            path.push(':');
            path.push_str(&p);
        }
        params.push(path);
        (Ty::Gopen, "GOPEN".to_string(), 1, "GOPEN:<filename>")
    } else {
        return Err(format!("unknown device/address \"{first}\""));
    };
    if matches!(ty, Ty::Exec | Ty::System) && params.len() > 1 {
        // Commands may hold colons.
        params = vec![params.join(":")];
    }
    let ok = match ty {
        Ty::Pipe => params.len() <= 1,
        _ => params.len() == nparams,
    };
    if !ok {
        return Err(format!(
            "{keyword}: wrong number of parameters ({} instead of {nparams}): usage: {usage}",
            params.len()
        ));
    }
    let opts = parse_opts(ty, &opts)?;
    Ok(Address {
        ty,
        keyword,
        params,
        opts,
    })
}

fn boolean(name: &str, v: Option<&str>) -> Result<bool, String> {
    match v.map(str::to_ascii_lowercase).as_deref() {
        None | Some("1") | Some("yes") | Some("true") | Some("on") => Ok(true),
        Some("0") | Some("no") | Some("false") | Some("off") => Ok(false),
        Some(other) => Err(format!("option \"{name}\": not a boolean: \"{other}\"")),
    }
}

fn value<'a>(name: &str, v: Option<&'a str>) -> Result<&'a str, String> {
    match v {
        Some(v) if !v.is_empty() => Ok(v),
        _ => Err(format!("option \"{name}\" requires a value")),
    }
}

/// Seconds as socat's timeval: a decimal number.
pub fn seconds(name: &str, v: &str) -> Result<f64, String> {
    v.parse::<f64>()
        .ok()
        .filter(|s| s.is_finite())
        .ok_or_else(|| format!("option \"{name}\": not a number of seconds: \"{v}\""))
}

fn parse_opts(ty: Ty, list: &[String]) -> Result<Opts, String> {
    let mut o = Opts::default();
    for item in list {
        if item.is_empty() {
            continue;
        }
        let (raw, v) = match item.split_once('=') {
            Some((n, v)) => (n, Some(v)),
            None => (item.as_str(), None),
        };
        let lower = raw.to_ascii_lowercase();
        let name = ALIASES
            .iter()
            .find(|(a, _)| *a == lower)
            .map_or(lower.as_str(), |(_, c)| c);
        if !OPTIONS.contains(&name) {
            if UNSUPPORTED_OPTIONS.contains(&name) {
                return Err(format!("option \"{raw}\" is not supported yet"));
            }
            return Err(format!("parseopts_table(): unknown option \"{raw}\""));
        }
        if !accepted(ty).contains(&name) {
            return Err(format!(
                "parseopts_table(): option \"{raw}\" not supported with this address type"
            ));
        }
        match name {
            "fork" => o.fork = boolean(raw, v)?,
            // `reuseaddr=` leaves the system default.
            "reuseaddr" if v == Some("") => o.reuseaddr = Some(false),
            "reuseaddr" => o.reuseaddr = Some(boolean(raw, v)?),
            "bind" => o.bind = Some(value(raw, v)?.to_string()),
            "backlog" => {
                o.backlog = Some(
                    value(raw, v)?
                        .parse()
                        .map_err(|_| format!("option \"{raw}\": not a number"))?,
                )
            }
            "connect-timeout" => o.connect_timeout = Some(seconds(raw, value(raw, v)?)?),
            "nodelay" => o.nodelay = boolean(raw, v)?,
            "creat" => o.creat = boolean(raw, v)?,
            "excl" => o.excl = boolean(raw, v)?,
            "trunc" => o.trunc = boolean(raw, v)?,
            "append" => o.append = boolean(raw, v)?,
            "mode" => {
                let s = value(raw, v)?;
                o.mode = Some(
                    u32::from_str_radix(s, 8)
                        .ok()
                        .filter(|m| *m <= 0o7777)
                        .ok_or_else(|| format!("option \"{raw}\": not an octal mode: \"{s}\""))?,
                );
            }
            "unlink-early" => o.unlink_early = boolean(raw, v)?,
            "unlink-close" => o.unlink_close = Some(boolean(raw, v)?),
            "pty" => o.pty = boolean(raw, v)?,
            "pipes" => o.pipes = boolean(raw, v)?,
            "stderr" => o.stderr = boolean(raw, v)?,
            "setsid" => o.setsid = boolean(raw, v)?,
            "ctty" => o.ctty = boolean(raw, v)?,
            "raw" => o.raw = boolean(raw, v)?,
            "echo" => o.echo = Some(boolean(raw, v)?),
            "link" => o.link = Some(value(raw, v)?.to_string()),
            "cert" => o.cert = Some(value(raw, v)?.to_string()),
            "key" => o.key = Some(value(raw, v)?.to_string()),
            "cafile" => o.cafile = Some(value(raw, v)?.to_string()),
            "verify" => o.verify = Some(boolean(raw, v)?),
            "commonname" => o.commonname = Some(value(raw, v)?.to_string()),
            "snihost" => o.snihost = Some(value(raw, v)?.to_string()),
            "no-sni" => o.no_sni = boolean(raw, v)?,
            _ => unreachable!("every name in OPTIONS is handled"),
        }
    }
    Ok(o)
}

/// Splits a command line for EXEC into words: blanks separate words,
/// quotes group them, backslash escapes one character.
pub fn words(cmd: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut have = false;
    let mut quote: Option<char> = None;
    let mut chars = cmd.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some('"'), '\\') | (None, '\\') => match chars.next() {
                Some(n) => {
                    cur.push(n);
                    have = true;
                }
                None => return Err("trailing backslash in command".to_string()),
            },
            (Some(_), c) => cur.push(c),
            (None, '"' | '\'') => {
                quote = Some(c);
                have = true;
            }
            (None, c) if c.is_whitespace() => {
                if have {
                    out.push(std::mem::take(&mut cur));
                    have = false;
                }
            }
            (None, c) => {
                cur.push(c);
                have = true;
            }
        }
    }
    if quote.is_some() {
        return Err("unterminated quote in command".to_string());
    }
    if have {
        out.push(cur);
    }
    if out.is_empty() {
        return Err("empty command".to_string());
    }
    Ok(out)
}

/// The keywords of the supported types, for help text.
pub fn keywords() -> impl Iterator<Item = &'static str> {
    TYPES.iter().map(|(k, ..)| *k)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Address {
        parse(s).unwrap()
    }

    #[test]
    fn stdio_forms() {
        assert_eq!(p("-").ty, Ty::Stdio);
        assert_eq!(p("stdio").ty, Ty::Stdio);
        assert_eq!(p("STDIN").ty, Ty::Stdin);
        assert_eq!(p("Stdout").ty, Ty::Stdout);
        assert_eq!(p("-").name(), "-");
    }

    #[test]
    fn tcp_params_and_options() {
        let a = p("tcp:127.0.0.1:8080,bind=127.0.0.1,connect-timeout=1.5,nodelay");
        assert_eq!(a.ty, Ty::Tcp(Family::Any));
        assert_eq!(a.params, ["127.0.0.1", "8080"]);
        assert_eq!(a.opts.bind.as_deref(), Some("127.0.0.1"));
        assert_eq!(a.opts.connect_timeout, Some(1.5));
        assert!(a.opts.nodelay);
        assert_eq!(a.name(), "TCP:127.0.0.1:8080");
    }

    #[test]
    fn ipv6_brackets() {
        let a = p("TCP6:[::1]:443");
        assert_eq!(a.ty, Ty::Tcp(Family::V6));
        assert_eq!(a.params, ["[::1]", "443"]);
        let l = p("TCP6-LISTEN:9000,bind=[::1],fork");
        assert_eq!(l.opts.bind.as_deref(), Some("[::1]"));
        assert!(l.opts.fork);
        assert!(l.is_listener());
    }

    #[test]
    fn listeners() {
        let l = p("TCP-L:80,reuseaddr=0,backlog=10");
        assert_eq!(l.ty, Ty::TcpListen(Family::Any));
        assert_eq!(l.opts.reuseaddr, Some(false));
        assert_eq!(l.opts.backlog, Some(10));
        assert_eq!(p("tcp4-listen:1").ty, Ty::TcpListen(Family::V4));
        assert_eq!(p("udp-l:1").ty, Ty::UdpListen(Family::Any));
        assert_eq!(p("udp6-recvfrom:1").ty, Ty::UdpRecvfrom(Family::V6));
        assert_eq!(p("UDP4-SENDTO:h:1").ty, Ty::UdpSendto(Family::V4));
    }

    #[test]
    fn reuseaddr_empty_is_off() {
        assert_eq!(p("TCP-LISTEN:1,reuseaddr=").opts.reuseaddr, Some(false));
        assert_eq!(p("TCP-LISTEN:1,reuseaddr").opts.reuseaddr, Some(true));
        assert_eq!(p("TCP-LISTEN:1").opts.reuseaddr, None);
    }

    #[test]
    fn files() {
        let a = p("OPEN:/tmp/x,creat,trunc,mode=0600");
        assert_eq!(a.ty, Ty::Open);
        assert!(a.opts.creat && a.opts.trunc);
        assert_eq!(a.opts.mode, Some(0o600));
        assert_eq!(p("CREATE:out,perm=644").opts.mode, Some(0o644));
        let g = p("/tmp/some:file,append");
        assert_eq!(g.ty, Ty::Gopen);
        assert_eq!(g.params, ["/tmp/some:file"]);
        assert!(g.opts.append);
        assert_eq!(p("./rel").ty, Ty::Gopen);
    }

    #[test]
    fn exec_and_system() {
        let a = p("EXEC:'sh -c \"echo a,b\"',pty,raw,echo=0,stderr,setsid,ctty");
        assert_eq!(a.ty, Ty::Exec);
        assert_eq!(a.params, ["sh -c \"echo a,b\""]);
        assert!(a.opts.pty && a.opts.raw && a.opts.stderr && a.opts.setsid && a.opts.ctty);
        assert_eq!(a.opts.echo, Some(false));
        let s = p("SYSTEM:echo a:b,pipes");
        assert_eq!(s.params, ["echo a:b"]);
        assert!(s.opts.pipes);
        assert!(p("exec:cat,ptmx").opts.pty);
    }

    #[test]
    fn pty_and_pipe() {
        let a = p("PTY,link=/tmp/tty0,raw,echo=0");
        assert_eq!(a.ty, Ty::Pty);
        assert_eq!(a.opts.link.as_deref(), Some("/tmp/tty0"));
        assert_eq!(p("PIPE").params.len(), 0);
        assert_eq!(p("PIPE:/tmp/fifo").params, ["/tmp/fifo"]);
        assert!(parse("PIPE:a:b").is_err());
    }

    #[test]
    fn unix_and_abstract() {
        assert_eq!(p("UNIX-CONNECT:/tmp/s").ty, Ty::UnixConnect);
        assert_eq!(p("unix:/tmp/s").ty, Ty::UnixClient);
        let l = p("UNIX-LISTEN:/tmp/s,fork,unlink-early,unlink-close=0,mode=600");
        assert!(l.opts.unlink_early && l.opts.fork);
        assert_eq!(l.opts.unlink_close, Some(false));
        assert_eq!(p("ABSTRACT-LISTEN:name").ty, Ty::AbstractListen);
        assert_eq!(p("ABSTRACT-CONNECT:name").ty, Ty::AbstractConnect);
        assert_eq!(p("ABSTRACT:name").ty, Ty::AbstractClient);
    }

    #[test]
    fn tls_options() {
        let a = p(
            "OPENSSL:localhost:443,cafile=ca.pem,cert=c.pem,key=k.pem,verify=0,cn=example,snihost=sni,no-sni",
        );
        assert_eq!(a.ty, Ty::Openssl);
        assert_eq!(a.opts.cafile.as_deref(), Some("ca.pem"));
        assert_eq!(a.opts.cert.as_deref(), Some("c.pem"));
        assert_eq!(a.opts.key.as_deref(), Some("k.pem"));
        assert_eq!(a.opts.verify, Some(false));
        assert_eq!(a.opts.commonname.as_deref(), Some("example"));
        assert_eq!(a.opts.snihost.as_deref(), Some("sni"));
        assert!(a.opts.no_sni);
        let l = p("SSL-L:4433,certificate=c.pem,fork");
        assert_eq!(l.ty, Ty::OpensslListen);
        assert_eq!(l.opts.cert.as_deref(), Some("c.pem"));
    }

    #[test]
    fn errors() {
        assert_eq!(
            parse("TCP:127.0.0.1").unwrap_err(),
            "TCP: wrong number of parameters (1 instead of 2): usage: TCP:<host>:<port>"
        );
        assert_eq!(
            parse("FOO:bar").unwrap_err(),
            "unknown device/address \"FOO\""
        );
        assert_eq!(
            parse("TCP:h:1,foo=3").unwrap_err(),
            "parseopts_table(): unknown option \"foo\""
        );
        assert_eq!(
            parse("OPEN:/etc/passwd,fork").unwrap_err(),
            "parseopts_table(): option \"fork\" not supported with this address type"
        );
        assert_eq!(
            parse("TCP:h:1,keepalive").unwrap_err(),
            "option \"keepalive\" is not supported yet"
        );
        assert_eq!(
            parse("SOCKS4:h:x:1").unwrap_err(),
            "address type \"SOCKS4\" is not supported yet"
        );
        assert_eq!(
            parse("ip4-sendto:h:1").unwrap_err(),
            "address type \"IP4-SENDTO\" is not supported yet"
        );
        assert_eq!(
            parse("3").unwrap_err(),
            "address type \"FD\" is not supported yet"
        );
        assert!(parse("STDIO!!STDOUT").unwrap_err().contains("dual"));
        assert!(parse("").is_err());
        assert!(parse("OPEN:'x").unwrap_err().contains("quote"));
        assert!(parse("TCP:[::1:1").unwrap_err().contains("brackets"));
        assert!(parse("OPEN:x\\").unwrap_err().contains("backslash"));
        assert!(parse("OPEN:x,mode=999").unwrap_err().contains("octal"));
        assert!(parse("OPEN:x,creat=maybe").unwrap_err().contains("boolean"));
        assert!(
            parse("TCP:h:1,bind")
                .unwrap_err()
                .contains("requires a value")
        );
        assert!(
            parse("TCP:h:1,connect-timeout=x")
                .unwrap_err()
                .contains("seconds")
        );
        assert!(parse("TCP-L:1,backlog=x").unwrap_err().contains("number"));
        assert!(parse("STDIO:x").unwrap_err().contains("wrong number"));
    }

    #[test]
    fn escapes_and_quotes() {
        let a = p("OPEN:a\\,b,creat");
        assert_eq!(a.params, ["a,b"]);
        let b = p("OPEN:\"x:y,z\"");
        assert_eq!(b.params, ["x:y,z"]);
        let c = p("SYSTEM:'echo \\'q'");
        assert_eq!(c.params, ["echo 'q"]);
        // Empty options are skipped.
        assert!(p("TCP:h:1,,nodelay").opts.nodelay);
    }

    #[test]
    fn booleans() {
        assert!(p("OPEN:x,creat=yes").opts.creat);
        assert!(!p("OPEN:x,creat=off").opts.creat);
        assert!(p("OPEN:x,creat=TRUE").opts.creat);
    }

    #[test]
    fn command_words() {
        assert_eq!(words("tr a-z A-Z").unwrap(), ["tr", "a-z", "A-Z"]);
        assert_eq!(
            words("sh -c 'echo  hi; exit 3'").unwrap(),
            ["sh", "-c", "echo  hi; exit 3"]
        );
        assert_eq!(
            words("a\\ b \"c \\\" d\" ''").unwrap(),
            ["a b", "c \" d", ""]
        );
        assert!(words("   ").is_err());
        assert!(words("'x").is_err());
        assert!(words("x\\").is_err());
    }

    #[test]
    fn keyword_list() {
        assert!(keywords().any(|k| k == "OPENSSL-LISTEN"));
    }
}
