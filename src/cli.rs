//! The documented command line, for -h, the man page and shell
//! completions. `opts` does the parsing, since socat's options take
//! attached values that clap does not handle.

use clap::{Arg, ArgAction, Command};

pub const ABOUT: &str = "Relay data between two addresses, like socat.";

pub const LONG_ABOUT: &str = "\
Relays data between two addresses, in both directions unless -u or -U is given. \
An address is TYPE:param:param,option=value,option, for example TCP:127.0.0.1:80 \
or UNIX-LISTEN:/tmp/s,fork. When one side reaches EOF, the other side's sending \
direction is shut down and socat-rs waits up to the -t timeout for the rest of \
the data before it exits.";

/// The supported address types, one line each.
pub const ADDRESSES: &str = "\
Addresses:
  -, STDIO, STDIN, STDOUT        standard input and output
  OPEN:<file>                    a file (creat, excl, trunc, append, mode)
  CREATE:<file>                  a file for writing, created or truncated
  GOPEN:<file>, <path with />    a file, or a unix socket if it is one
  PIPE, PIPE:<file>              an unnamed pipe (echo), or a named one
  EXEC:<command>                 a program run without a shell
  SYSTEM:<shell command>         a program run with /bin/sh -c
                                 (pty, pipes, stderr, setsid, ctty, raw, echo)
  PTY                            a new pseudo terminal (link, raw, echo)
  TCP:<host>:<port>              TCP client; TCP4, TCP6 (bind, connect-timeout, nodelay)
  TCP-LISTEN:<port>              TCP server; TCP4-LISTEN, TCP6-LISTEN
                                 (fork, reuseaddr, bind, backlog)
  UDP:<host>:<port>              UDP client; UDP4, UDP6
  UDP-LISTEN:<port>              UDP server for the first peer
  UDP-SENDTO:<host>:<port>       unconnected UDP client
  UDP-RECVFROM:<port>            UDP server answering the last peer
  UNIX-CONNECT:<file>            unix stream socket client
  UNIX-LISTEN:<file>             unix socket server (fork, unlink-early, mode)
  UNIX-CLIENT:<file>             unix stream or datagram client
  ABSTRACT-CONNECT:<name>        the same in the abstract namespace;
  ABSTRACT-LISTEN:<name>         also ABSTRACT-CLIENT
  OPENSSL:<host>:<port>          TLS client (cert, key, cafile, verify, commonname,
                                 snihost, no-sni)
  OPENSSL-LISTEN:<port>          TLS server (cert, key, cafile, verify, fork)

Other socat address types and options are reported as not supported yet.";

pub const LOGGING: &str = "\
Logging: -lf FILE writes messages to FILE instead of stderr, -ls back to stderr. \
-d prints notice messages, -ddd info, -dddd debug; -d0 to -d4 set the level \
directly (0: errors only). The -v and -x dumps always go to stderr.";

pub const EXIT_STATUS: &str = "\
Exit status: 0 when the transfer ended normally (EOF or a timeout), 1 on errors, \
including a child program of EXEC or SYSTEM that exited with a failure status, and \
128 plus the signal number when stopped by SIGINT, SIGTERM or SIGHUP.";

pub const CAUTION: &str = "\
EXEC and SYSTEM run commands, and listeners accept connections from anyone who can \
reach the port; TCP-LISTEN binds to every address unless bind= is given.";

/// The command description used by -h, the man page and completions.
pub fn command() -> Command {
    let flag = |id: &'static str, short: char, help: &'static str| {
        Arg::new(id)
            .short(short)
            .help(help)
            .action(ArgAction::SetTrue)
    };
    let value = |id: &'static str, short: char, name: &'static str, help: &'static str| {
        Arg::new(id)
            .short(short)
            .value_name(name)
            .help(help)
            .action(ArgAction::Set)
    };
    Command::new("socat-rs")
        .version(env!("CARGO_PKG_VERSION"))
        .about(ABOUT)
        .long_about(LONG_ABOUT)
        .override_usage("socat-rs [OPTIONS] <ADDRESS> <ADDRESS>")
        .disable_help_flag(true)
        .disable_version_flag(true)
        .arg(
            Arg::new("debug")
                .short('d')
                .help("Print notice messages (repeat for info and debug)")
                .action(ArgAction::Count),
        )
        .arg(flag("text", 'v', "Dump the data as text to stderr"))
        .arg(flag(
            "hex",
            'x',
            "Dump the data in hex to stderr (with -v: hex and text)",
        ))
        .arg(flag(
            "left",
            'u',
            "Unidirectional: from the first address to the second only",
        ))
        .arg(flag(
            "right",
            'U',
            "Unidirectional: from the second address to the first only",
        ))
        .arg(value(
            "close-timeout",
            't',
            "SECS",
            "After EOF on one side, wait this long for the other (default 0.5)",
        ))
        .arg(value(
            "idle-timeout",
            'T',
            "SECS",
            "Exit after this long without data (below 0: never)",
        ))
        .arg(value(
            "bufsize",
            'b',
            "SIZE",
            "Bytes moved per step (default 8192)",
        ))
        .arg(flag(
            "ipv4",
            '4',
            "Prefer IPv4 for names and listeners (the default)",
        ))
        .arg(flag("ipv6", '6', "Prefer IPv6 for names and listeners"))
        .arg(flag("help", 'h', "Print help").action(ArgAction::Help))
        .arg(flag("version", 'V', "Print version").action(ArgAction::Version))
        .arg(
            Arg::new("man")
                .long("man")
                .hide(true)
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("completions")
                .long("completions")
                .value_name("SHELL")
                .hide(true),
        )
        .arg(
            Arg::new("addresses")
                .value_name("ADDRESS")
                .num_args(2)
                .help("The two addresses, TYPE:params,options"),
        )
        .after_help(format!(
            "Logging: -lf FILE logs to FILE, -ls to stderr (the default).\n\n{ADDRESSES}"
        ))
}

/// The -h text.
pub fn help() -> String {
    command().render_help().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn help_lists_options_and_addresses() {
        let h = help();
        for want in [
            "-t <SECS>",
            "-x",
            "OPENSSL-LISTEN",
            "-lf FILE",
            "Usage: socat-rs",
        ] {
            assert!(h.contains(want), "{want} missing:\n{h}");
        }
        assert!(!h.contains("--man"));
        command().debug_assert();
    }
}
