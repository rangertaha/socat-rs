# socat-rs

[![Build](https://github.com/rangertaha/socat-rs/actions/workflows/release.yml/badge.svg)](https://github.com/rangertaha/socat-rs/actions/workflows/release.yml)
[![Coverage](https://img.shields.io/endpoint?url=https://rangertaha.github.io/socat-rs/coverage.json)](https://rangertaha.github.io/socat-rs/)
[![Release](https://img.shields.io/github/v/release/rangertaha/socat-rs)](https://github.com/rangertaha/socat-rs/releases/latest)
[![crates.io](https://img.shields.io/crates/v/socat-rs.svg)](https://crates.io/crates/socat-rs)
[![Docs](https://img.shields.io/badge/docs-site-blue.svg)](https://rangertaha.github.io/socat-rs/)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Rust 1.88+](https://img.shields.io/badge/rust-1.88%2B-orange.svg)](https://www.rust-lang.org)
[![Dependencies](https://deps.rs/repo/github/rangertaha/socat-rs/status.svg)](https://deps.rs/repo/github/rangertaha/socat-rs)
[![Downloads](https://img.shields.io/github/downloads/rangertaha/socat-rs/total)](https://github.com/rangertaha/socat-rs/releases)
[![Stars](https://img.shields.io/github/stars/rangertaha/socat-rs)](https://github.com/rangertaha/socat-rs/stargazers)

A Rust rewrite of a subset of socat. It relays bytes in both directions
between two addresses written in socat's syntax, `TYPE:params,option=value`,
and takes socat's command line, so `socat-rs - TCP:127.0.0.1:80` does what
`socat - TCP:127.0.0.1:80` does (see [Compared with socat](#compared-with-socat)).

* TCP and UDP over IPv4 and IPv6, clients and listeners, with `fork` for one child process per connection
* Unix and abstract sockets, TLS clients and servers (rustls), with certificate checks
* Standard input and output, files, named and unnamed pipes, pseudo terminals
* Programs run with `EXEC` and `SYSTEM` over a socketpair, pipes or a pty
* Half-close like socat: EOF on one side shuts down the other side's sending direction, and `-t` limits the wait for the rest
* `-u` and `-U` for one direction, `-T` inactivity timeout, `-b` block size
* socat's `-v` and `-x` data dumps and `-d` messages, in socat's format

![socat-rs relaying TCP on loopback with -x -v and -d](docs/images/socat-rs.png)

EXEC and SYSTEM run commands, and listeners accept connections from anyone
who can reach the port. `TCP-LISTEN` binds to every address unless `bind=`
is given, so use `bind=127.0.0.1` for local tests and run it with care.

## Requirements

* Linux (it uses ptys, abstract sockets and `poll`)
* [Rust](https://www.rust-lang.org/tools/install) 1.88 or newer (edition 2024) to build it

## Installation

Download the `.deb`, `.rpm` or tarball for x86_64 or aarch64 from the
[Releases](https://github.com/rangertaha/socat-rs/releases) page. All of them
hold a static binary, so they install on any distribution release.

```bash
sudo dpkg -i socat-rs_0.1.0-1_amd64.deb      # or _arm64.deb
# or
sudo rpm -i socat-rs-0.1.0-1.x86_64.rpm      # or .aarch64.rpm
```

From crates.io:

```bash
cargo install socat-rs
```

From source:

```bash
git clone https://github.com/rangertaha/socat-rs
cd socat-rs
cargo build --release
```

## Usage

```
socat-rs [OPTIONS] <ADDRESS> <ADDRESS>
```

An address is a type, its parameters after `:` and its options after `,`:
`TCP-LISTEN:8000,bind=127.0.0.1,fork`. Types are not case sensitive, `-` is
standard input and output, and a name with a `/` in it is a file.

An upper-casing TCP service, and a client:

```
$ socat-rs TCP-LISTEN:8000,bind=127.0.0.1,fork 'SYSTEM:tr a-z A-Z' &
$ echo hello | socat-rs - TCP:127.0.0.1:8000
HELLO
```

Copy a file in one direction:

```
$ socat-rs -u OPEN:numbers.txt CREATE:copy.txt
$ cmp numbers.txt copy.txt && echo same
same
```

What goes over the wire, as text (`-v`), hex (`-x`) or both:

```
$ printf 'GET / HTTP/1.0\r\n\r\n' | socat-rs -v -u - STDOUT > /dev/null
> 2026/12/15 09:24:07.000530040  length=18 from=0 to=17
GET / HTTP/1.0\r
\r
```

A TLS echo server and a client that checks its certificate:

```
$ openssl req -x509 -newkey rsa:2048 -nodes -days 30 -subj /CN=localhost \
    -addext subjectAltName=DNS:localhost -keyout key.pem -out cert.pem
$ socat-rs OPENSSL-LISTEN:8443,bind=127.0.0.1,cert=cert.pem,key=key.pem,verify=0 PIPE &
$ echo "over tls" | socat-rs -d - OPENSSL:localhost:8443,cafile=cert.pem
2026/12/15 09:24:07 socat-rs[1555154] N reading from and writing to stdio
2026/12/15 09:24:07 socat-rs[1555154] N opening connection to AF=2 127.0.0.1:8443
2026/12/15 09:24:07 socat-rs[1555154] N successfully connected from local address AF=2 127.0.0.1:38998
2026/12/15 09:24:07 socat-rs[1555154] N SSL connection using TLS13_AES_256_GCM_SHA384
2026/12/15 09:24:07 socat-rs[1555154] N starting data transfer loop with FDs [0,1] and [5,5]
2026/12/15 09:24:07 socat-rs[1555154] N socket 1 (fd 0) is at EOF
over tls
2026/12/15 09:24:07 socat-rs[1555154] N socket 2 (fd 5) is at EOF
2026/12/15 09:24:07 socat-rs[1555154] N exiting with status 0
```

Without `cafile=` the system's CA certificates are used, which do not know
a self-signed certificate:

```
$ echo x | socat-rs - OPENSSL:localhost:8443
2026/12/15 09:24:08 socat-rs[1555162] E SSL_connect(): invalid peer certificate: Other(OtherError(CaUsedAsEndEntity))
$ echo $?
1
```

Two linked pseudo terminals, for serial port tests:

```
$ socat-rs -d -d PTY,link=ttyV0,raw,echo=0 PTY,link=ttyV1,raw,echo=0
2026/12/15 09:24:08 socat-rs[1555163] N PTY is /dev/pts/1
2026/12/15 09:24:08 socat-rs[1555163] N PTY is /dev/pts/7
2026/12/15 09:24:08 socat-rs[1555163] N starting data transfer loop with FDs [3,5] and [6,8]
```

A unix socket service; the socket file is removed when the listener stops:

```
$ socat-rs UNIX-LISTEN:app.sock,fork EXEC:date &
$ socat-rs - UNIX-CONNECT:app.sock < /dev/null
Tue Dec 15 09:24:08 AM EST 2026
```

Address types and options that socat has and socat-rs does not are
reported, and the exit status is 1:

```
$ socat-rs - SOCKS4:proxy:example.com:80
2026/12/15 09:24:08 socat-rs[1555168] E address type "SOCKS4" is not supported yet
$ socat-rs - TCP:127.0.0.1:8000,keepalive
2026/12/15 09:24:08 socat-rs[1555169] E option "keepalive" is not supported yet
```

Options:

| Option | Meaning |
|---|---|
| `-d`, `-dd`, `-ddd`, `-dddd`, `-d0` to `-d4` | Message level: notice, info, debug; `-d0` errors only |
| `-v`, `-x` | Dump the data to stderr as text, hex, or both |
| `-u`, `-U` | One direction: first to second address, or second to first |
| `-t SECS` | After EOF on one side, wait this long for the other (default 0.5) |
| `-T SECS` | Exit after this long without data (below 0: never) |
| `-b SIZE` | Bytes moved per step (default 8192) |
| `-4`, `-6` | IP version for names and listeners that do not give one (default 4) |
| `-lf FILE`, `-ls` | Messages to a file, or to stderr (the default) |
| `-h`, `-V` | Help and version |

When one side reaches EOF, socat-rs shuts down the sending direction of the
other address (shutdown for sockets, close for pipes and programs) and keeps
moving data the other way for up to `-t` seconds. The exit status is 0 when
the transfer ends normally, 1 on errors (also when a program started with
EXEC or SYSTEM exits with a failure status), and 128 plus the signal number
on SIGINT, SIGTERM or SIGHUP.

## Supported addresses

| Address | Options |
|---|---|
| `-`, `STDIO`, `STDIN`, `STDOUT` | |
| `OPEN:<file>`, `CREATE:<file>`, `GOPEN:<file>` or a path with `/` | `creat`, `excl`, `trunc`, `append`, `mode`/`perm`, `unlink-early`, `unlink-close` |
| `PIPE`, `PIPE:<file>` | `mode`, `unlink-early`, `unlink-close` |
| `EXEC:<command>`, `SYSTEM:<shell command>` | `pty`, `pipes`, `stderr`, `setsid`, `ctty`, `raw`, `echo` |
| `PTY` | `link`, `raw`, `echo`, `unlink-close` |
| `TCP:<host>:<port>`, `TCP4:`, `TCP6:` | `bind`, `connect-timeout`, `nodelay` |
| `TCP-LISTEN:<port>`, `TCP4-LISTEN:`, `TCP6-LISTEN:` | `fork`, `reuseaddr` (on by default, as in socat 1.8), `bind`, `backlog`, `nodelay` |
| `UDP:<host>:<port>`, `UDP4:`, `UDP6:`, `UDP-SENDTO:` | `bind` |
| `UDP-LISTEN:<port>`, `UDP-RECVFROM:<port>` and the 4 and 6 forms | `bind`, `reuseaddr` |
| `UNIX-CONNECT:<file>`, `UNIX-CLIENT:<file>` | |
| `UNIX-LISTEN:<file>` | `fork`, `unlink-early`, `unlink-close`, `mode` |
| `ABSTRACT-CONNECT:<name>`, `ABSTRACT-CLIENT:<name>`, `ABSTRACT-LISTEN:<name>` | `fork` on the listener |
| `OPENSSL:<host>:<port>` | `cert`, `key`, `cafile`, `verify`, `commonname`, `snihost`, `no-sni`, and the TCP options |
| `OPENSSL-LISTEN:<port>` | `cert`, `key`, `cafile`, `verify`, and the TCP-LISTEN options |

socat's short names work too: `TCP-L`, `UDP-L`, `UNIX-L`, `UNIX`, `LOCAL`,
`SSL`, `SSL-L`, `FILE`, `CREAT`, `TCP-CONNECT`, `OPENSSL-CONNECT`, as do
option aliases such as `perm`, `certificate`, `cn` and `openssl-cafile`.

Not supported yet, and reported as such: `FD` (and bare numbers), `STDERR`,
`SHELL`, `READLINE`, `SOCKS4`, `SOCKS4A`, `SOCKS5`, `PROXY`, `TUN`,
`INTERFACE`, `SOCKETPAIR`, `IP-*`, `SCTP-*`, `DCCP-*`, `UDPLITE-*`,
`VSOCK-*`, `POSIXMQ-*`, `UDP-DATAGRAM`, `UDP-RECV`, `UNIX-SENDTO`,
`UNIX-RECVFROM`, `UNIX-RECV`, the `ABSTRACT` datagram types,
`OPENSSL-DTLS-*`, dual addresses (`a!!b`), `fork` on UDP and on the
second address, and socat options such as `range`, `max-children`,
`retry`, `crlf`, `ignoreeof`, `keepalive`, `su`, `chroot`, `capath`,
`cipher`, `-D`, `-r`, `-R`, `-L`, `-W`, `-ly`, `-lp`, `-lu` and
`--statistics`.

## Compared with socat

This is a clean-room reimplementation, written from the socat man page and
black-box comparison, not from socat's source. `scripts/compare.sh` runs
socat 1.8.0.3 and socat-rs on the same loopback scenarios and compares the
bytes that come out, the exit status and the `-x` and `-v` dumps (time
stamps masked). Scenarios with a server run all four pairings: socat and
socat-rs as server, each with socat and socat-rs as client. All 37 cases
match: stdio through unnamed and named pipes, `-x`, `-v` and `-x -v` dumps
of text and binary data in large and small blocks, EXEC over pipes, a
socketpair and a pty, SYSTEM with stderr, half-close to `wc -c`, `-u` and
`-U` file copies, `creat,append` and GOPEN, nine error cases (messages and
exit status), TCP, TCP6, UDP, UDP-SENDTO to UDP-RECVFROM, unix and abstract
sockets, `-u` over TCP, TLS with a CA file, TLS with client certificates and
a failed certificate check. `make compare` runs it and the ignored test
`tests/compare.rs`.

| socat | socat-rs |
|---|---|
| `-d`, `-v`, `-x`, `-u`, `-U`, `-t`, `-T`, `-b`, `-lf`, `-ls`, `-4`, `-6` | same |
| messages `2026/12/15 10:00:00 socat[1234] N ...` | same format, named `socat-rs` |
| `-v` and `-x` dumps | same format |
| TLS through OpenSSL | rustls with ring: TLS 1.2 and 1.3, no `cipher`, `capath`, `dhparams` or CRLs |
| `fork` on any listener | TCP, unix, abstract and TLS listeners |
| `-D`, `-r`, `-R`, `-L`, `-W`, `-s`, `-S`, syslog | not supported |

Other differences:

* `STDIN STDOUT` without `-u` moves data one way after a warning; socat
  also tries to read standard output and fails when it is write-only.
* A program started with EXEC or SYSTEM that exits with a failure status
  always gives exit status 1; socat notices it only when the child exits
  before the transfer ends.
* A self-signed certificate marked as a CA (as `openssl req -x509` makes
  them) is trusted as a peer certificate only when it is in `cafile=`
  itself, which is how OpenSSL treats it.
* `OPENSSL-LISTEN` with `verify=1` (the default) asks for a client
  certificate, as socat does; `commonname=` is only checked by clients.
* Error texts for TLS come from rustls, not OpenSSL.

## Documentation

The docs site at https://rangertaha.github.io/socat-rs/ is published by the
Pages workflow when a release is tagged. `socat-rs -h` and the man page in
the packages list every option and address type. See also
[CONTRIBUTING.md](CONTRIBUTING.md), [SECURITY.md](SECURITY.md) and the
[CHANGELOG](CHANGELOG.md).

## TODO

* `fork` for UDP listeners, `range` and `max-children`
* `FD`, `STDERR`, `SHELL`, `READLINE` and `SOCKETPAIR` addresses
* SOCKS4, SOCKS5 and HTTP CONNECT proxies
* Raw IP, SCTP, VSOCK and the datagram forms of UDP and unix sockets
* Dual addresses (`a!!b`)
* `-r` and `-R` raw dumps, `-D`, `-L`, `-W`, syslog logging
* `crlf`, `ignoreeof`, `retry`, `keepalive` and the socket buffer options
* `capath`, `cipher`, `min-proto-version` and `commonname` on TLS listeners
