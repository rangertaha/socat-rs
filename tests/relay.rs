//! End-to-end runs of socat-rs on loopback addresses and temporary unix
//! sockets.

mod common;

use std::fs;
use std::io::{Read, Write};
use std::net::{TcpStream, UdpSocket};
use std::os::unix::fs::FileTypeExt;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use common::{Server, free_tcp_port, free_udp_port, has_ipv6, run};

fn tcp_listen(port: u16, extra: &str) -> String {
    format!("TCP-LISTEN:{port},bind=127.0.0.1{extra}")
}

fn tcp(port: u16) -> String {
    format!("TCP:127.0.0.1:{port}")
}

#[test]
fn stdio_tcp_echo_through_listener() {
    let port = free_tcp_port();
    let mut srv = Server::listen(&[&tcp_listen(port, ""), "PIPE"]);
    let out = run(&["-", &tcp(port)], b"hello over tcp\n");
    assert_eq!(out.code(), Some(0), "{}", out.stderr);
    assert_eq!(out.text(), "hello over tcp\n");
    assert!(srv.wait().success());
    let log = srv.log();
    assert!(
        log.contains("accepting connection from AF=2 127.0.0.1:"),
        "{log}"
    );
    assert!(log.contains("exiting with status 0"), "{log}");
}

#[test]
fn tcp6_echo() {
    if !has_ipv6() {
        return;
    }
    let port = free_tcp_port();
    let mut srv = Server::listen(&[&format!("TCP6-LISTEN:{port},bind=[::1]"), "PIPE"]);
    let out = run(&["-", &format!("TCP6:[::1]:{port}")], b"six\n");
    assert_eq!(out.text(), "six\n", "{}", out.stderr);
    assert!(srv.wait().success());
    assert!(srv.log().contains("AF=10 [::1]"));
}

#[test]
fn fork_serves_several_clients() {
    let port = free_tcp_port();
    let mut srv = Server::listen(&[&tcp_listen(port, ",fork,reuseaddr"), "EXEC:tr a-z A-Z"]);
    let clients: Vec<_> = (0..5)
        .map(|i| {
            thread::spawn(move || {
                let msg = format!("client number {i}\n");
                let out = run(&["-", &tcp(port)], msg.as_bytes());
                (out.code(), out.text(), msg.to_uppercase())
            })
        })
        .collect();
    for c in clients {
        let (code, got, want) = c.join().unwrap();
        assert_eq!(code, Some(0));
        assert_eq!(got, want);
    }
    // Still listening after the clients are done.
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.write_all(b"again\n").unwrap();
    s.shutdown(std::net::Shutdown::Write).unwrap();
    let mut back = String::new();
    s.read_to_string(&mut back).unwrap();
    assert_eq!(back, "AGAIN\n");
    let st = srv.stop();
    assert_eq!(st.code(), Some(128 + libc::SIGTERM), "{}", srv.log());
    let log = srv.log();
    assert!(
        log.matches("forked off child process").count() >= 6,
        "{log}"
    );
    assert!(log.contains("W exiting on signal 15"), "{log}");
}

#[test]
fn udp_round_trip() {
    let port = free_udp_port();
    let mut srv = Server::listen(&[
        "-T",
        "5",
        &format!("UDP-LISTEN:{port},bind=127.0.0.1,reuseaddr"),
        "PIPE",
    ]);
    let out = run(
        &["-t", "1", "-", &format!("UDP:127.0.0.1:{port}")],
        b"ping\n",
    );
    assert_eq!(out.code(), Some(0), "{}", out.stderr);
    assert_eq!(out.text(), "ping\n");
    srv.stop();
    assert!(
        srv.log()
            .contains("accepting UDP connection from AF=2 127.0.0.1:")
    );
}

#[test]
fn udp_sendto_recvfrom() {
    let port = free_udp_port();
    let _srv = Server::listen(&[&format!("UDP-RECVFROM:{port},bind=127.0.0.1"), "PIPE"]);
    let out = run(
        &[
            "-t",
            "1",
            "-",
            &format!("UDP-SENDTO:127.0.0.1:{port},bind=127.0.0.1"),
        ],
        b"datagram\n",
    );
    assert_eq!(out.text(), "datagram\n", "{}", out.stderr);
}

#[test]
fn udp_idle_timeout_ends_listener() {
    let port = free_udp_port();
    let mut srv = Server::listen(&[
        "-T",
        "0.3",
        &format!("UDP-LISTEN:{port},bind=127.0.0.1"),
        "PIPE",
    ]);
    let c = UdpSocket::bind("127.0.0.1:0").unwrap();
    c.send_to(b"x", ("127.0.0.1", port)).unwrap();
    let mut b = [0u8; 4];
    c.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    assert_eq!(c.recv(&mut b).unwrap(), 1);
    assert!(srv.wait().success());
    assert!(srv.log().contains("inactivity timeout triggered"));
}

#[test]
fn unix_sockets() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("relay.sock");
    let p = path.to_str().unwrap();
    let mut srv = Server::listen(&[&format!("UNIX-LISTEN:{p},mode=600"), "PIPE"]);
    assert!(fs::metadata(&path).unwrap().file_type().is_socket());
    let out = run(&["-", &format!("UNIX-CONNECT:{p}")], b"unix data\n");
    assert_eq!(out.text(), "unix data\n", "{}", out.stderr);
    assert!(srv.wait().success());
    // The socket file goes away with the listener.
    assert!(!path.exists());
}

#[test]
fn unix_client_gopen_and_fork() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("f.sock");
    let p = path.to_str().unwrap();
    let mut srv = Server::listen(&[
        &format!("UNIX-LISTEN:{p},fork,unlink-early"),
        "EXEC:tr a-z A-Z",
    ]);
    let out = run(&["-", &format!("UNIX-CLIENT:{p}")], b"client\n");
    assert_eq!(out.text(), "CLIENT\n", "{}", out.stderr);
    // A path with a slash is opened with GOPEN, which connects to sockets.
    let out = run(&["-", p], b"gopen\n");
    assert_eq!(out.text(), "GOPEN\n", "{}", out.stderr);
    // Forked children leave the socket file alone; the parent removes it.
    assert!(path.exists());
    srv.stop();
    assert!(!path.exists(), "{}", srv.log());
}

#[test]
fn abstract_sockets() {
    let name = format!("socat-rs-test-{}", std::process::id());
    let mut srv = Server::listen(&[&format!("ABSTRACT-LISTEN:{name}"), "PIPE"]);
    let out = run(&["-", &format!("ABSTRACT-CONNECT:{name}")], b"abstract\n");
    assert_eq!(out.text(), "abstract\n", "{}", out.stderr);
    assert!(srv.wait().success());
    let mut srv = Server::listen(&[&format!("ABSTRACT-LISTEN:{name}"), "PIPE"]);
    let out = run(&["-", &format!("ABSTRACT-CLIENT:{name}")], b"client\n");
    assert_eq!(out.text(), "client\n", "{}", out.stderr);
    assert!(srv.wait().success());
}

#[test]
fn unix_connect_refused() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("none.sock");
    let out = run(&["-", &format!("UNIX-CONNECT:{}", p.display())], b"");
    assert_eq!(out.code(), Some(1));
    assert!(
        out.stderr.contains("No such file or directory"),
        "{}",
        out.stderr
    );
}

#[test]
fn file_copy() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("in.bin");
    let dst = dir.path().join("out.bin");
    let data: Vec<u8> = (0..300_000u32).map(|i| (i * 7 % 251) as u8).collect();
    fs::write(&src, &data).unwrap();
    let out = run(
        &[
            "-u",
            &format!("OPEN:{}", src.display()),
            &format!("CREATE:{}", dst.display()),
        ],
        b"",
    );
    assert_eq!(out.code(), Some(0), "{}", out.stderr);
    assert_eq!(fs::read(&dst).unwrap(), data);
    // -U copies the other way; a small -b makes many blocks.
    let back = dir.path().join("back.bin");
    let out = run(
        &[
            "-U",
            "-b",
            "1000",
            &format!("CREATE:{}", back.display()),
            &format!("OPEN:{}", dst.display()),
        ],
        b"",
    );
    assert_eq!(out.code(), Some(0), "{}", out.stderr);
    assert_eq!(fs::read(&back).unwrap(), data);
}

#[test]
fn file_options() {
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("log.txt");
    let fp = f.display().to_string();
    for line in ["one\n", "two\n"] {
        let out = run(
            &["-u", "-", &format!("OPEN:{fp},creat,append,mode=600")],
            line.as_bytes(),
        );
        assert_eq!(out.code(), Some(0), "{}", out.stderr);
    }
    assert_eq!(fs::read_to_string(&f).unwrap(), "one\ntwo\n");
    // GOPEN appends too.
    let out = run(&["-u", "-", &fp], b"three\n");
    assert_eq!(out.code(), Some(0), "{}", out.stderr);
    assert_eq!(fs::read_to_string(&f).unwrap(), "one\ntwo\nthree\n");
    // trunc empties it first.
    let out = run(&["-u", "-", &format!("OPEN:{fp},trunc")], b"new\n");
    assert_eq!(out.code(), Some(0), "{}", out.stderr);
    assert_eq!(fs::read_to_string(&f).unwrap(), "new\n");
    // excl refuses an existing file.
    let out = run(&["-u", "-", &format!("OPEN:{fp},creat,excl")], b"x");
    assert_eq!(out.code(), Some(1));
    assert!(out.stderr.contains("File exists"), "{}", out.stderr);
    // Reading a file to stdout, both directions: the file has no more data.
    let out = run(&[&format!("OPEN:{fp}"), "-"], b"");
    assert_eq!(out.text(), "new\n");
    // unlink-close removes it afterwards.
    let out = run(&["-u", &format!("OPEN:{fp},unlink-close"), "STDOUT"], b"");
    assert_eq!(out.text(), "new\n");
    assert!(!f.exists());
    let out = run(&["-u", &format!("OPEN:{fp}"), "-"], b"");
    assert_eq!(out.code(), Some(1));
    assert!(
        out.stderr.contains("No such file or directory"),
        "{}",
        out.stderr
    );
}

#[test]
fn stdin_stdout_addresses() {
    let out = run(&["STDIN", "STDOUT"], b"oneway\n");
    assert_eq!(out.text(), "oneway\n");
    assert!(
        out.stderr.contains("only supports read-only"),
        "{}",
        out.stderr
    );
    let out = run(&["-u", "STDOUT", "STDIN"], b"x");
    assert_eq!(out.code(), Some(1));
    assert!(
        out.stderr
            .contains("read-only mode but only supports write-only"),
        "{}",
        out.stderr
    );
}

#[test]
fn named_and_unnamed_pipes() {
    let dir = tempfile::tempdir().unwrap();
    let fifo = dir.path().join("fifo");
    let out = run(
        &["-", &format!("PIPE:{}", fifo.display())],
        b"through a fifo\n",
    );
    assert_eq!(out.text(), "through a fifo\n", "{}", out.stderr);
    assert!(!fifo.exists());
    let out = run(&["-", "PIPE"], b"unnamed\n");
    assert_eq!(out.text(), "unnamed\n");
}

#[test]
fn exec_with_pipes_and_socketpair() {
    let out = run(&["-", "EXEC:tr a-z A-Z,pipes"], b"pipes\n");
    assert_eq!(out.text(), "PIPES\n");
    let out = run(&["-", "EXEC:/usr/bin/tr a-z A-Z"], b"socketpair\n");
    assert_eq!(out.text(), "SOCKETPAIR\n");
    let out = run(&["-", "SYSTEM:echo to-stderr >&2; cat,stderr"], b"cat\n");
    assert_eq!(out.text(), "to-stderr\ncat\n");
    let out = run(&["-", "SYSTEM:echo pipe-stderr >&2,pipes,stderr"], b"");
    assert_eq!(out.text(), "pipe-stderr\n");
}

#[test]
fn exec_with_pty() {
    let out = run(&["-", "EXEC:tty,pty"], b"");
    assert!(out.text().starts_with("/dev/pts/"), "{out:?}");
    let out = run(&["-", "EXEC:cat,pty,raw,echo=0"], b"pty data\n");
    assert_eq!(out.text(), "pty data\n");
    // With setsid and ctty the pty is the child's controlling terminal.
    let out = run(
        &[
            "-",
            "SYSTEM:test -t 0 && tty && echo && ps -o tty= -p $$,pty,setsid,ctty,stderr",
        ],
        b"",
    );
    let text = out.text();
    assert!(text.starts_with("/dev/pts/"), "{out:?}");
    // The echo is for uutils' tty, which prints no newline. With the others
    // it leaves an empty line.
    assert!(
        text.lines()
            .filter(|l| !l.trim().is_empty())
            .nth(1)
            .is_some_and(|l| l.trim().starts_with("pts/")),
        "{out:?}"
    );
}

#[test]
fn child_exit_status() {
    let out = run(&["-", "SYSTEM:exit 3"], b"");
    assert_eq!(out.code(), Some(1));
    assert!(
        out.stderr.contains("exited with status 3"),
        "{}",
        out.stderr
    );
    let out = run(&["-", "EXEC:no-such-program-here"], b"");
    assert_eq!(out.code(), Some(1));
    assert!(
        out.stderr.contains("No such file or directory"),
        "{}",
        out.stderr
    );
    let out = run(&["-", "EXEC:'unterminated"], b"");
    assert_eq!(out.code(), Some(1));
}

#[test]
fn pty_address_with_link() {
    let dir = tempfile::tempdir().unwrap();
    let link = dir.path().join("tty");
    let l = link.to_str().unwrap();
    let mut srv = Server::start(
        &[&format!("PTY,link={l},raw,echo=0"), "PIPE"],
        "starting data transfer loop",
    );
    let target = fs::read_link(&link).unwrap();
    assert!(target.starts_with("/dev/pts/"));
    let mut tty = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&link)
        .unwrap();
    tty.write_all(b"through a pty\n").unwrap();
    // Read in a thread so a missing echo fails the test instead of hanging.
    let (tx, rx) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let mut got = Vec::new();
        let mut b = [0u8; 64];
        while !got.ends_with(b"\n") {
            match tty.read(&mut b) {
                Ok(n) if n > 0 => got.extend_from_slice(&b[..n]),
                _ => break,
            }
        }
        let _ = tx.send(got);
    });
    let got = rx
        .recv_timeout(Duration::from_secs(10))
        .expect("no echo through the pty");
    assert_eq!(got, b"through a pty\n");
    srv.stop();
    assert!(!link.exists());
}

fn tls_files(dir: &std::path::Path) -> (String, String) {
    let ck =
        rcgen::generate_simple_self_signed(vec!["localhost".into(), "127.0.0.1".into()]).unwrap();
    let cert = dir.join("cert.pem");
    let key = dir.join("key.pem");
    fs::write(&cert, ck.cert.pem()).unwrap();
    fs::write(&key, ck.signing_key.serialize_pem()).unwrap();
    (cert.display().to_string(), key.display().to_string())
}

#[test]
fn tls_echo_and_verify() {
    let dir = tempfile::tempdir().unwrap();
    let (cert, key) = tls_files(dir.path());
    let port = free_tcp_port();
    let mut srv = Server::listen(&[
        &format!("OPENSSL-LISTEN:{port},bind=127.0.0.1,fork,cert={cert},key={key},verify=0"),
        "PIPE",
    ]);
    // Trusting the cert, by IP address and by name.
    for host in ["127.0.0.1", "localhost"] {
        let out = run(
            &["-", &format!("OPENSSL:{host}:{port},cafile={cert}")],
            b"secret\n",
        );
        assert_eq!(out.code(), Some(0), "{}", out.stderr);
        assert_eq!(out.text(), "secret\n");
    }
    // An unknown issuer fails.
    let out = run(
        &["-", &format!("OPENSSL:127.0.0.1:{port},cafile={key}")],
        b"x",
    );
    assert_eq!(out.code(), Some(1));
    let out = run(
        &[
            "-",
            &format!("OPENSSL:127.0.0.1:{port},cafile={}", "/nonexistent.pem"),
        ],
        b"x",
    );
    assert_eq!(out.code(), Some(1));
    // The system store does not know a self-signed cert.
    let out = run(&["-", &format!("OPENSSL:127.0.0.1:{port}")], b"x");
    assert_eq!(out.code(), Some(1));
    assert!(
        out.stderr
            .contains("SSL_connect(): invalid peer certificate"),
        "{}",
        out.stderr
    );
    // A name the cert does not hold fails.
    let out = run(
        &[
            "-",
            &format!("OPENSSL:127.0.0.1:{port},cafile={cert},commonname=other.example"),
        ],
        b"x",
    );
    assert_eq!(out.code(), Some(1));
    assert!(out.stderr.contains("not valid for name"), "{}", out.stderr);
    // verify=0 accepts it, with an SNI name of our choosing.
    let out = run(
        &[
            "-",
            &format!("OPENSSL:127.0.0.1:{port},verify=0,snihost=example.test"),
        ],
        b"unverified\n",
    );
    assert_eq!(out.text(), "unverified\n", "{}", out.stderr);
    srv.stop();
}

/// A self-signed certificate marked as a CA, as `openssl req -x509` makes
/// them, is trusted when it is the cafile itself, on both sides.
#[test]
fn tls_self_signed_ca_certificate() {
    use rcgen::{BasicConstraints, CertificateParams, IsCa, KeyPair};
    let dir = tempfile::tempdir().unwrap();
    let mut params = CertificateParams::new(vec!["localhost".to_string()]).unwrap();
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    let kp = KeyPair::generate().unwrap();
    let c = params.self_signed(&kp).unwrap();
    let cert = dir.path().join("ca-cert.pem");
    // Certificate and key in one file, as socat's cert= takes them.
    fs::write(&cert, format!("{}{}", c.pem(), kp.serialize_pem())).unwrap();
    let cert = cert.display().to_string();
    let port = free_tcp_port();
    let mut srv = Server::listen(&[
        &format!("OPENSSL-LISTEN:{port},bind=127.0.0.1,fork,cert={cert},cafile={cert}"),
        "PIPE",
    ]);
    let out = run(
        &[
            "-",
            &format!("OPENSSL:localhost:{port},cafile={cert},cert={cert}"),
        ],
        b"pinned\n",
    );
    assert_eq!(out.text(), "pinned\n", "{}", out.stderr);
    // The name still has to match.
    let out = run(
        &[
            "-",
            &format!("OPENSSL:127.0.0.1:{port},cafile={cert},cert={cert}"),
        ],
        b"x",
    );
    assert_eq!(out.code(), Some(1));
    assert!(out.stderr.contains("NotValidForName"), "{}", out.stderr);
    srv.stop();
}

#[test]
fn tls_client_certificates() {
    let dir = tempfile::tempdir().unwrap();
    let (cert, key) = tls_files(dir.path());
    let port = free_tcp_port();
    let mut srv = Server::listen(&[
        &format!("SSL-L:{port},bind=127.0.0.1,fork,cert={cert},key={key},cafile={cert}"),
        "EXEC:tr a-z A-Z",
    ]);
    let out = run(
        &[
            "-",
            &format!("SSL:localhost:{port},cafile={cert},cert={cert},key={key}"),
        ],
        b"mutual\n",
    );
    assert_eq!(out.text(), "MUTUAL\n", "{}", out.stderr);
    // Without a client certificate the server refuses.
    let out = run(
        &["-", &format!("SSL:localhost:{port},cafile={cert}")],
        b"anon\n",
    );
    assert_eq!(out.text(), "");
    assert_eq!(out.code(), Some(1), "{}", out.stderr);
    srv.stop();
    assert!(srv.log().contains("SSL_accept()"), "{}", srv.log());
    // A listener without a certificate is an error.
    let out = run(
        &[&format!("OPENSSL-LISTEN:{port},bind=127.0.0.1"), "-"],
        b"",
    );
    assert_eq!(out.code(), Some(1));
    assert!(out.stderr.contains("needs option cert"));
}

#[test]
fn half_close_reaches_the_server() {
    let port = free_tcp_port();
    let _srv = Server::listen(&[&tcp_listen(port, ""), "SYSTEM:wc -c"]);
    // wc prints its count only after EOF, which has to travel through the
    // TCP connection and the server's socketpair.
    let data = vec![b'z'; 100_000];
    let out = run(&["-", &tcp(port)], &data);
    assert_eq!(out.code(), Some(0), "{}", out.stderr);
    assert_eq!(out.text().trim(), "100000");
}

#[test]
fn close_timeout_after_eof() {
    let port = free_tcp_port();
    let _srv = Server::listen(&[&tcp_listen(port, ""), "SYSTEM:sleep 10"]);
    let out = run(&["-t", "0.3", "-", &tcp(port)], b"x");
    assert_eq!(out.code(), Some(0), "{}", out.stderr);
    assert!(
        out.elapsed >= Duration::from_millis(300),
        "{:?}",
        out.elapsed
    );
    assert!(out.elapsed < Duration::from_secs(5), "{:?}", out.elapsed);
}

#[test]
fn inactivity_timeout() {
    let port = free_tcp_port();
    let _srv = Server::listen(&[&tcp_listen(port, ""), "SYSTEM:sleep 10"]);
    // stdin stays open, so only -T ends the transfer.
    let start = Instant::now();
    let child = Command::new(common::BIN)
        .args(["-d", "-d", "-T", "0.3", "-", &tcp(port)])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    assert!(start.elapsed() < Duration::from_secs(5));
    assert!(String::from_utf8_lossy(&out.stderr).contains("inactivity timeout triggered"));
}

#[test]
fn unidirectional_modes() {
    let port = free_tcp_port();
    let mut srv = Server::listen(&[&tcp_listen(port, ""), "PIPE"]);
    // -u: data goes to the echo server but nothing comes back.
    let out = run(&["-u", "-", &tcp(port)], b"one way\n");
    assert_eq!(out.code(), Some(0), "{}", out.stderr);
    assert_eq!(out.text(), "");
    srv.stop();
    // -U: only the server's data is written.
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("from-server");
    let port = free_tcp_port();
    let _srv = Server::listen(&[&tcp_listen(port, ""), "SYSTEM:echo from-server"]);
    let out = run(&["-U", &format!("CREATE:{}", f.display()), &tcp(port)], b"");
    assert_eq!(out.code(), Some(0), "{}", out.stderr);
    assert_eq!(fs::read_to_string(&f).unwrap(), "from-server\n");
}

#[test]
fn hex_and_text_dumps() {
    let out = run(&["-x", "-", "PIPE"], b"hi\n");
    assert_eq!(out.text(), "hi\n");
    let lines: Vec<&str> = out.stderr.lines().collect();
    assert_eq!(lines.len(), 4, "{}", out.stderr);
    assert!(lines[0].starts_with("> 2"), "{}", out.stderr);
    assert!(lines[0].ends_with("  length=3 from=0 to=2"));
    assert_eq!(lines[1], " 68 69 0a");
    assert!(lines[2].starts_with("< 2"));
    let out = run(&["-x", "-v", "-u", "-", "STDOUT"], b"ab\n");
    assert!(
        out.stderr
            .ends_with(" 61 62 0a                                         ab.\n--\n"),
        "{}",
        out.stderr
    );
    let out = run(&["-v", "-u", "-", "STDOUT"], b"a\r\n");
    assert!(
        out.stderr.ends_with("length=3 from=0 to=2\na\\r\n"),
        "{}",
        out.stderr
    );
}

#[test]
fn log_file_and_levels() {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("socat.log");
    let out = run(
        &["-d", "-d", "-lf", log.to_str().unwrap(), "-", "PIPE"],
        b"x",
    );
    assert_eq!(out.code(), Some(0));
    assert_eq!(out.stderr, "");
    let text = fs::read_to_string(&log).unwrap();
    assert!(
        text.contains(" N starting data transfer loop with FDs [0,1]"),
        "{text}"
    );
    assert!(text.contains("socat-rs["));
    let out = run(&["-d0", "STDIN", "STDOUT"], b"");
    assert_eq!(out.stderr, "", "warnings are off with -d0");
    let out = run(&["-lf", "/nonexistent/dir/log", "-", "-"], b"");
    assert_eq!(out.code(), Some(1));
}

#[test]
fn command_line_errors() {
    let cases: &[(&[&str], &str)] = &[
        (&[], "exactly 2 addresses required (there are 0)"),
        (&["-Z", "-", "-"], "unknown option \"-Z\""),
        (&["-D", "-", "-"], "option \"-D\" is not supported yet"),
        (
            &["-", "SOCKS4:h:x:1"],
            "address type \"SOCKS4\" is not supported yet",
        ),
        (&["-", "FOO:bar"], "unknown device/address \"FOO\""),
        (&["-", "TCP:127.0.0.1"], "wrong number of parameters"),
        (
            &["-", "TCP:127.0.0.1:1,keepalive"],
            "option \"keepalive\" is not supported yet",
        ),
        (
            &["-", "OPEN:/etc/hostname,fork"],
            "not supported with this address type",
        ),
        (
            &["-", "TCP-LISTEN:1,bind=127.0.0.1,fork"],
            "fork is only supported on the first address",
        ),
        (&["-", "TCP:127.0.0.1:nosuchservice"], "unknown service"),
        (
            &["-", "TCP4:[::1]:1"],
            "no address of the requested IP version",
        ),
    ];
    for (args, want) in cases {
        let out = run(args, b"");
        assert_eq!(out.code(), Some(1), "{args:?}");
        assert!(out.stderr.contains(" E "), "{args:?}: {}", out.stderr);
        assert!(out.stderr.contains(want), "{args:?}: {}", out.stderr);
    }
}

#[test]
fn connection_refused() {
    let port = free_tcp_port();
    let out = run(&["-d", "-d", "-", &tcp(port)], b"");
    assert_eq!(out.code(), Some(1));
    assert!(
        out.stderr
            .contains(&format!("E TCP:127.0.0.1:{port}: Connection refused")),
        "{}",
        out.stderr
    );
    let out = run(
        &[
            "-",
            &format!("TCP:127.0.0.1:{port},connect-timeout=2,bind=127.0.0.1,nodelay"),
        ],
        b"",
    );
    assert_eq!(out.code(), Some(1));
}

#[test]
fn listener_port_in_use() {
    let busy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = busy.local_addr().unwrap().port();
    let out = run(
        &[
            &format!("TCP-LISTEN:{port},bind=127.0.0.1,reuseaddr=0"),
            "-",
        ],
        b"",
    );
    assert_eq!(out.code(), Some(1));
    assert!(
        out.stderr.contains("Address already in use"),
        "{}",
        out.stderr
    );
}

#[test]
fn info_options() {
    let out = run(&["-h"], b"");
    assert_eq!(out.code(), Some(0));
    assert!(
        out.text()
            .contains("Usage: socat-rs [OPTIONS] <ADDRESS> <ADDRESS>")
    );
    let out = run(&["-V"], b"");
    assert_eq!(
        out.text(),
        format!("socat-rs {}\n", env!("CARGO_PKG_VERSION"))
    );
    let out = run(&["--man"], b"");
    assert!(out.text().starts_with(".ie"), "{}", out.text());
    for shell in ["bash", "zsh", "fish"] {
        let out = run(&["--completions", shell], b"");
        assert!(out.text().contains("socat-rs"), "{shell}");
    }
    let out = run(&["--completions", "nosh"], b"");
    assert_eq!(out.code(), Some(1));
}

#[test]
fn tcp_client_with_nodelay_and_bind() {
    let port = free_tcp_port();
    let mut srv = Server::listen(&[&tcp_listen(port, ",nodelay,backlog=2"), "PIPE"]);
    let out = run(
        &[
            "-",
            &format!("TCP4:localhost:{port},nodelay,bind=127.0.0.1,connect-timeout=3"),
        ],
        b"opts\n",
    );
    assert_eq!(out.text(), "opts\n", "{}", out.stderr);
    assert!(srv.wait().success());
}

#[test]
fn sigint_stops_a_waiting_listener() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("wait.sock");
    let mut srv = Server::listen(&[&format!("UNIX-LISTEN:{}", p.display()), "-"]);
    srv.signal(libc::SIGINT);
    assert_eq!(srv.wait().code(), Some(128 + libc::SIGINT));
    assert!(!p.exists());
}
