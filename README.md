<p align="center">
  <img src="web/public/icon-192.png" alt="" width="96">
</p>

# Jo

[![CI](https://github.com/martinjuhasz/jo/actions/workflows/ci.yml/badge.svg)](https://github.com/martinjuhasz/jo/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/martinjuhasz/jo)](https://github.com/martinjuhasz/jo/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

**English** · [Deutsch](README.de.md)

A self-hosted inbox for everything your servers and agents want to tell you, or
**ask** you. Send a message with `curl`, get a push notification on your phone,
tap an answer, and the waiting script carries on.

One user, one container, one SQLite file.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: light)" srcset="docs/images/inbox-light.png">
    <img src="docs/images/inbox-dark.png" alt="Inbox with a stack of questions and a list of messages below" width="260">
  </picture>
  &nbsp;
  <picture>
    <source media="(prefers-color-scheme: light)" srcset="docs/images/question-light.png">
    <img src="docs/images/question-dark.png" alt="A question with two buttons and details" width="260">
  </picture>
  &nbsp;
  <picture>
    <source media="(prefers-color-scheme: light)" srcset="docs/images/settings-light.png">
    <img src="docs/images/settings-dark.png" alt="Settings with streams and senders" width="260">
  </picture>
</p>

> The app speaks English and German: it follows your browser language and can be
> switched in the settings. API error messages and CLI output are in English.

## Features

- **Questions, not just notifications**: buttons, single or multiple choice, free text
- **Wait for the answer** in the same HTTP call (`?wait=300`), or get it via signed webhook
- **Web Push** to an installable PWA, on iOS too, with no third-party app or account
- **Streams** with their own colour and push level (loud, silent, off)
- **Sender tokens** limited to the streams you choose, revocable at any time
- **Images**, Markdown, links, priorities, deadlines, and keys that update instead of duplicate
- **Incoming webhooks** from other services with a configurable mapping, templates for Grafana and iosbackup
- **OIDC login** with PKCE

## Install

You need a reverse proxy with HTTPS (Web Push requires it) and an OIDC provider
such as Authelia, Authentik, Keycloak or Pocket ID.

1. Create a **public client** (PKCE, no secret) at your provider with the
   redirect URI `https://jo.example.com/auth/callback`.
2. Copy [compose.yaml](compose.yaml), adjust the environment and start it:

   ```sh
   docker compose up -d
   ```

3. Open Jo and **sign in right away**: the first account to sign in becomes the
   owner, every other account is rejected from then on.
4. On your phone, add Jo to the home screen and turn on push under
   *Settings*.

| Variable | Meaning |
|---|---|
| `JO_BASE_URL` | public address, e.g. `https://jo.example.com` |
| `JO_OIDC_ISSUER` | issuer URL of your OIDC provider |
| `JO_OIDC_CLIENT_ID` | ID of the public client |
| `JO_DATA_DIR` | folder for `jo.db` and `images/`, `/data` in the image |
| `JO_LISTEN` | default `0.0.0.0:8080` |

Everything worth backing up is in the data folder, including the VAPID key for
Web Push that Jo creates on first start.

## Send

Create a sender in the settings or on the command line. The token is shown once:

```sh
docker compose exec jo jo sender add my-agent agents,server
```

Send a message:

```sh
curl -H "Authorization: Bearer $JO_TOKEN" \
  -d stream=agents -d title="Deploy finished" \
  https://jo.example.com/api/v1/messages
```

Ask a question and wait up to five minutes for the answer:

```sh
curl -H "Authorization: Bearer $JO_TOKEN" \
  -d stream=agents -d title="Restart the web server?" \
  -d buttons="No,Restart!" -d expires_in=15m \
  "https://jo.example.com/api/v1/messages?wait=300"
```

```json
{"id":"…","status":"answered","answer":{"action":"Restart","selected":[],"text":null}}
```

`status` is `open`, `answered`, `expired`, `resolved` or `withdrawn`. If it is
still `open` when the wait ends, ask again with `GET …/{id}?wait=300`. Only treat
`answered` with the action you expect as consent; **`expired` never means yes**.
A message that offers nothing to choose is answered with the action `read` once
you have marked it as read.

With an image:

```sh
curl -H "Authorization: Bearer $JO_TOKEN" \
  -F stream=server -F title="Motion at the front door" -F image=@snap.jpg \
  https://jo.example.com/api/v1/messages
```

### Fields

Send them as a form, multipart or JSON.

| Field | Meaning |
|---|---|
| `stream`, `title` | required |
| `text` | Markdown, sanitised |
| `link` | http or https address |
| `value` | short figure for the list, e.g. `91 %` |
| `priority` | `low`, `normal`, `high` |
| `key` | replaces this sender's open message with the same key |
| `buttons` | `Yes,No`, up to 4; a trailing `!` marks a dangerous one and the app asks for confirmation |
| `select`, `multiple` | pick from a list, one or several |
| `input` | free text, alone or in addition to `select` |
| `expires_in` | deadline, e.g. `30s`, `15m`, `2h`, `1d` |
| `webhook`, `webhook_secret` | called on `answered` and `expired`; see below |
| `image` | PNG, JPEG, WebP or GIF up to 5 MiB (multipart only) |

### Other calls

All use the same token and only reach the sender's own messages.

| Call | Effect |
|---|---|
| `GET /api/v1/messages/{id}?wait=60` | read the status or wait for it |
| `PATCH /api/v1/messages/{id}` | change an open message, without a new push |
| `PUT /api/v1/messages/{id}/image` | attach an image to an open message |
| `POST /api/v1/messages/{id}/resolve` | mark as resolved |
| `DELETE /api/v1/messages/{id}` | withdraw |
| `POST /api/v1/grafana?stream=server` | Grafana alerting webhooks with the built-in template, no mapping needed |
| `POST /api/v1/hooks` | incoming webhook with your own mapping; see below |

### Incoming webhooks

Services that send their own fixed JSON can post straight to Jo. Add a mapping to
the sender under *Settings* (templates for **Grafana** and
[**iosbackup**](https://github.com/razeencheng/iosbackup) are included) and use
one of these addresses:

- `POST /api/v1/hooks` with the usual `Authorization: Bearer …` header
- `POST /api/v1/hooks/<token>` for services that cannot send headers. The token
  may then show up in proxy logs, so give the service its own sender.

```json
{
  "key": "backup-{device.id}",
  "title": "{title|'Backup'}",
  "text": "{message}",
  "event": "{type}",
  "rules": {
    "failed": { "do": "send", "priority": "high" },
    "success": { "do": "resolve" },
    "*": { "do": "ignore" }
  }
}
```

| Field | Meaning |
|---|---|
| `title` | required; like `key`, `text`, `link` and `value` a template |
| `stream` | fixed stream; default is the sender's first one |
| `priority` | `low`, `normal`, `high`, or `{"from": "{severity}", "map": {"critical": "high"}}` |
| `items` | path to a list; every entry becomes its own message and placeholders refer to it |
| `event`, `rules` | picks a rule by value, ignoring case; `*` matches the rest, no match means ignore |

`do` is `send`, `resolve` (closes the open message with the same `key`) or
`ignore`. A rule can override `key`, `title`, `text`, `link`, `value` and
`priority`. Updating an open message only pushes again when it becomes `high`.

Placeholders: `{a.b}` nested field, `{a|b|'text'}` first one that is not empty,
`{a.*}` first simple value, `{a}` on an object lists all its fields. There are no
loops or calculations; use a tool like n8n or Node-RED for those.

### Answer webhooks

A sender may only call URLs that start with a prefix you approved:

```sh
docker compose exec jo jo sender add node-red agents --hook http://nodered:1880/hooks/
```

End prefixes with a `/`. With a `webhook_secret`, the raw body is signed with
HMAC-SHA256 and sent as `X-Jo-Signature: sha256=…`.

## Develop

Rust (axum, SQLite) and Svelte 5, built into a single binary. See
[CONTRIBUTING.md](CONTRIBUTING.md); `scripts/dev.sh` starts everything on
`localhost:8080` without OIDC and fills a fresh data directory with demo data.

The server speaks English only. The web app's texts live in `web/src/locales`:
`en.js` is the source and every other file there is a translation.

## License

[MIT](LICENSE). The bundled font [Manrope](https://github.com/sharanda/manrope) is licensed under the SIL Open Font License 1.1.
