# Contributing

Thanks for taking a look. Bug reports and small focused pull requests are welcome.

## Build and test

```bash
make              # list the targets
make build        # cargo build --release
make check        # fmt-check, clippy and the tests, as CI runs them
make e2e          # end-to-end relay tests on loopback addresses
make compare      # side-by-side comparison with the installed socat
make cov          # line coverage (needs cargo-llvm-cov)
```

You can also run the tools directly:

```bash
cargo test
cargo run -- -d -d - TCP:127.0.0.1:8000
```

The parsers and dump formats have unit tests. The end-to-end tests in
`tests/relay.rs` start socat-rs listeners on 127.0.0.1, ::1, temporary unix
sockets and abstract names only, and stop every process they start. The TLS
tests make a throwaway certificate with rcgen. The comparison needs socat,
Python 3, `ss` and `openssl`; its test is `#[ignore]`d.

When you test listeners by hand, give them `bind=127.0.0.1`: without it
`TCP-LISTEN` and the other listeners accept connections on every address.

## Code style

Run these before opening a pull request:

```bash
make fmt
make lint
```

Keep pull requests small and focused on one change. Update CHANGELOG.md when the
change is user-facing.

## Clean-room rule

This is a clean-room reimplementation. Do not copy or translate code from
socat. Work from the socat man page and black-box comparison: the
comparison script runs both programs on the same scenarios and compares
what comes out; it never reads socat's source.

## Releases

1. Bump `version` in `Cargo.toml` and add a section to `CHANGELOG.md`.
2. Commit.
3. Tag `vX.Y.Z` (matching the Cargo.toml version) and push the tag.
4. Start the release: `gh workflow run release.yml --ref vX.Y.Z`

The release workflow builds the `.deb`, `.rpm` and a
static tarball and attaches them to a GitHub Release.

## Code of conduct

This project follows the [Code of Conduct](CODE_OF_CONDUCT.md).
