# Changelog

All notable changes to this project are kept here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and this project uses
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.1.0] - 2026-12-15

### Added

- socat's command line, `socat-rs [options] <address> <address>`, with the
  address syntax TYPE:params,option=value,... including brackets for IPv6,
  quotes and backslash escapes, socat's short names and option aliases.
- Addresses STDIO (`-`), STDIN, STDOUT, OPEN, CREATE, GOPEN (and paths),
  PIPE (named and unnamed), EXEC and SYSTEM over a socketpair, pipes or a
  pty, PTY with link, raw and echo, TCP, TCP4, TCP6 and their LISTEN forms
  with fork, reuseaddr, bind and backlog, UDP, UDP-LISTEN, UDP-SENDTO,
  UDP-RECVFROM, UNIX-CONNECT, UNIX-LISTEN, UNIX-CLIENT, ABSTRACT-CONNECT,
  ABSTRACT-LISTEN and ABSTRACT-CLIENT.
- OPENSSL and OPENSSL-LISTEN on rustls with cert, key, cafile, verify,
  commonname, snihost and no-sni, including client certificates.
- The transfer loop with socat's half-close rules: EOF on one side shuts
  down the other side's sending direction, -t limits the wait for the rest,
  -T ends the transfer after a time without data.
- Options -d (to -dddd and -d0 to -d4), -v and -x dumps in socat's format,
  -u, -U, -t, -T, -b, -4, -6, -lf, -ls, -h and -V, and messages in socat's
  format.
- Clear errors for socat address types and options that are not supported
  yet.
- .deb, .rpm and tarballs for x86_64 and aarch64, all with a static musl
  binary, a man page and bash, zsh and fish completions.
- Unit tests for the address and option parsers and the dump formats,
  end-to-end tests on loopback addresses and unix sockets, and a
  side-by-side comparison with socat.

[Unreleased]: https://github.com/rangertaha/socat-rs/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/rangertaha/socat-rs/releases/tag/v0.1.0
