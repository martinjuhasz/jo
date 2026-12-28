# Contributing

Issues and pull requests are welcome, in English or German. For larger changes,
please open an issue first so we can agree on the approach. Jo is deliberately
small: one user, one container, SQLite.

## Setup

You need Rust 1.89 or newer, Node.js 24 and pnpm.

```sh
scripts/dev.sh   # builds the web app, starts on localhost:8080, login without OIDC
```

`JO_DEV_LOGIN=1`, which the script sets, disables authentication. Never use it on
a server others can reach.

## Checks

CI runs these. The web app must be built first because it is embedded in the
binary.

```sh
(cd web && pnpm install && pnpm build)
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```

`tests/flow.rs` runs against a real server on a free port. New behaviour should
come with a test there. Code comments and interface texts are in German.

## Releases

1. Bump `version` in `Cargo.toml`, run `cargo check`, and add a section to
   `CHANGELOG.md`.
2. Tag the commit on `main` with `v<version>` and push the tag to GitHub.
3. The release workflow builds the images for amd64 and arm64 and publishes the
   GitHub release.
