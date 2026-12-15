//! Side by side with the socat installed on the system, on loopback
//! addresses. Ignored by default, since it needs socat:
//!
//!     cargo test --test compare -- --ignored
//!
//! scripts/compare.sh runs more cases.

mod common;

use common::{BIN, Server, free_tcp_port, run_prog, socat};

/// The -x and -v dumps with the time stamps masked.
fn masked(stderr: &str) -> String {
    stderr
        .lines()
        .map(|l| match l.find("  length=") {
            Some(i) if l.starts_with("> ") || l.starts_with("< ") => {
                format!("{} TIME{}", &l[..1], &l[i..])
            }
            _ => l.to_string(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
#[ignore = "needs socat"]
fn same_dumps_and_data_as_socat() {
    let Some(socat) = socat() else {
        eprintln!("socat not found, skipping");
        return;
    };
    let mut binary: Vec<u8> = (0..=255u8).collect();
    binary.extend_from_slice(b"text line\nanother\r\n");
    let cases: &[(&[&str], &[u8])] = &[
        (&["-", "PIPE"], b"hello\n"),
        (&["-x", "-", "PIPE"], b"hello\n"),
        (&["-x", "-v", "-u", "-", "STDOUT"], &binary),
        (&["-v", "-u", "-", "STDOUT"], &binary),
        (
            &["-x", "-v", "-b", "5", "-u", "-", "STDOUT"],
            b"0123456789abcdef\n",
        ),
        (&["-", "EXEC:tr a-z A-Z,pipes"], b"exec\n"),
        (&["-", "SYSTEM:wc -c"], &binary),
    ];
    for (args, input) in cases {
        let ours = run_prog(BIN, args, input);
        let theirs = run_prog(&socat, args, input);
        assert_eq!(ours.code(), theirs.code(), "{args:?}");
        assert_eq!(ours.stdout, theirs.stdout, "{args:?}");
        assert_eq!(masked(&ours.stderr), masked(&theirs.stderr), "{args:?}");
    }
}

#[test]
#[ignore = "needs socat"]
fn same_exit_status_as_socat() {
    let Some(socat) = socat() else {
        return;
    };
    let port = free_tcp_port().to_string();
    let refused = format!("TCP:127.0.0.1:{port}");
    let cases: &[&[&str]] = &[
        &[],
        &["-Z", "-", "-"],
        &["-", "FOO:bar"],
        &["-", "TCP:127.0.0.1"],
        &["-", "OPEN:/nonexistent/file"],
        &["-", &refused],
        &["-t"],
    ];
    for args in cases {
        let ours = run_prog(BIN, args, b"");
        let theirs = run_prog(&socat, args, b"");
        assert_eq!(ours.code(), theirs.code(), "{args:?}");
    }
}

#[test]
#[ignore = "needs socat"]
fn interoperates_with_socat_over_tcp() {
    let Some(socat) = socat() else {
        return;
    };
    for (server, client) in [(BIN, socat.as_str()), (socat.as_str(), BIN)] {
        let port = free_tcp_port();
        let listen = format!("TCP-LISTEN:{port},bind=127.0.0.1,reuseaddr");
        let mut srv = Server::start_prog(server, &[&listen, "SYSTEM:wc -c"], "listening on");
        let data = vec![b'q'; 50_000];
        let out = run_prog(client, &["-", &format!("TCP:127.0.0.1:{port}")], &data);
        assert_eq!(out.code(), Some(0), "{}", out.stderr);
        assert_eq!(out.text().trim(), "50000");
        srv.wait();
    }
}
