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

On a data directory without a database the script loads demo senders and
messages from `scripts/demo-data.sh`. Delete `data/` to start over, or point
`JO_DATA_DIR` and `PORT` at a second instance. The screenshots in `docs/images`
show that demo data at 390×844.

## Checks

CI runs these. The web app must be built first because it is embedded in the
binary.

```sh
(cd web && pnpm install && pnpm build && pnpm test)
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```

`tests/flow.rs` runs against a real server on a free port. New behaviour should
come with a test there.

## Language

Code, comments, commit messages, API errors and CLI output are in English. The
web app takes its texts from `web/src/locales`: `en.js` is the source, `de.js`
the German translation, and `pnpm test` checks that both have the same keys and
placeholders. To add a language, add a file there and register it in
`web/src/lib/i18n.svelte.js` and `web/src/locales/locales.test.js`.

## Pull requests

GitHub is a mirror of the maintainer's Forgejo, and the mirror overwrites it.
Pull requests are therefore not merged with the button on GitHub: the maintainer
merges them locally and pushes the result to Forgejo.

Renovate keeps the dependencies up to date there (`renovate.json`). It merges
every update by itself, major versions included, once `.forgejo/workflows/ci.yml`
passes: the checks above, and an image that builds and starts.

## Releases

Merged dependency updates are released by themselves: every night `.forgejo/workflows/release.yml`
tags a patch version on Forgejo. If changes by people are waiting on `main` as well, it leaves the
release to them. Everything else is released by hand:

1. Bump `version` in `Cargo.toml`, run `cargo check`, and add a section to
   `CHANGELOG.md`.
2. Tag the commit on `main` with `v<version>` and push the tag to the maintainer's
   Forgejo, which mirrors it to GitHub.
3. The release workflow builds the images for amd64 and arm64 and publishes the
   GitHub release.
