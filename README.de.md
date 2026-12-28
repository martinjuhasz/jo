# Jo

[English](README.md) · **Deutsch**

Posteingang für alles, was Server und Agenten melden oder fragen. Eine PWA für einen Nutzer, ein Container, SQLite.

Funktionen: Streams, Posteingang, Verlauf, alle Antwortarten, Warten auf die Antwort (`?wait=…`), asynchroner Webhook-Rückkanal, Bildanhänge, Ändern offener Meldungen, Grafana-Adapter, Web Push, Absender-Token, Verwaltung in der Oberfläche und Anmeldung über OIDC.

## Senden

```sh
curl -H "Authorization: Bearer $JO_TOKEN" \
  -d stream=agents -d title="Deploy fertig" \
  https://jo.example.com/api/v1/messages
```

Frage stellen und bis zu fünf Minuten auf die Antwort warten:

```sh
curl -H "Authorization: Bearer $JO_TOKEN" \
  -d stream=agents -d title="Webserver neu starten?" \
  -d buttons="Nein,Neu starten!" -d expires_in=15m \
  "https://jo.example.com/api/v1/messages?wait=300"
```

Mit Bild (Multipart oder separat per `PUT`):

```sh
curl -H "Authorization: Bearer $JO_TOKEN" \
  -F stream=kameras -F title="Bewegung an der Haustür" -F image=@snap.jpg \
  https://jo.example.com/api/v1/messages
```

Die Antwort: `{"id":"…","status":"answered","answer":{"action":"Neu starten","selected":[],"text":null},…}`.
`status` ist `open`, `answered`, `expired`, `resolved` oder `withdrawn`. Abgelaufen ist nie eine Zustimmung.

| Feld | Bedeutung |
|---|---|
| `stream`, `title` | Pflicht |
| `text` | Markdown, wird bereinigt |
| `link` | http- oder https-Adresse |
| `value` | kurzer Kennwert für die Liste, z. B. `91 %` |
| `priority` | `low`, `normal`, `high` |
| `key` | gleiche offene Meldung desselben Absenders wird ersetzt statt verdoppelt |
| `buttons` | `Ja,Nein`; ein `!` am Ende heißt gefährlich, die App fragt nach. Namen mit Komma nur als JSON |
| `select`, `multiple` | Auswahl aus einer Liste, einfach oder mehrfach |
| `input` | Freitext, allein oder zusätzlich zur Auswahl |
| `expires_in` | Frist, z. B. `30s`, `15m`, `2h`, `1d` |
| `webhook`, `webhook_secret` | optionaler Rückkanal bei `answered`/`expired` (URL muss zu den freigegebenen Präfixen des Absenders passen; mit Secret als `X-Jo-Signature: sha256=…`) |
| `image` | Bildanhang (PNG, JPEG, WebP, GIF, max. 5 MiB) bei `multipart/form-data` oder via `PUT /api/v1/messages/{id}/image` |

Felder als Formular, Multipart oder als JSON. Weitere Aufrufe, alle mit demselben Token und nur für eigene Meldungen:

- `GET /api/v1/messages/{id}?wait=60` fragt den Stand ab oder wartet darauf
- `PATCH /api/v1/messages/{id}` ändert Felder einer offenen Meldung (ohne erneuten Push)
- `PUT /api/v1/messages/{id}/image` hängt ein Bild an eine offene Meldung an
- `POST /api/v1/messages/{id}/resolve` meldet erledigt
- `DELETE /api/v1/messages/{id}` zieht zurück
- `POST /api/v1/grafana?stream=server` nimmt Grafana-Alerting-Webhooks an (`firing` → anlegen/aktualisieren per `fingerprint`, `resolved` → automatisch erledigen)

## Absender

```sh
jo sender add mein-agent agents [--hook http://nodered:1880/hooks/]   # zeigt den Token ein einziges Mal
jo sender list
jo sender revoke mein-agent
```

Im Container: `docker exec jo jo sender add …` — oder direkt in der App unter **Einstellungen**.

## Betrieb

Fertige Images liegen unter `ghcr.io/martinjuhasz/jo`, eine Vorlage in [compose.yaml](compose.yaml).
Jo gehört hinter einen Reverse-Proxy mit HTTPS; ohne HTTPS gibt es kein Web Push.

| Variable | Bedeutung |
|---|---|
| `JO_BASE_URL` | öffentliche Adresse, z. B. `https://jo.example.com` |
| `JO_DATA_DIR` | Ordner für `jo.db` und `images/`, im Image `/data` |
| `JO_LISTEN` | Standard `0.0.0.0:8080` |
| `JO_OIDC_ISSUER`, `JO_OIDC_CLIENT_ID` | OIDC-Anbieter und öffentlicher Client (PKCE, ohne Secret), Rückruf `…/auth/callback` |

Wer sich als Erstes anmeldet, ist der Besitzer; jedes andere Konto wird danach abgewiesen. Also direkt nach dem ersten Start selbst anmelden.
Der VAPID-Schlüssel für Web Push entsteht beim ersten Start und liegt in der Datenbank.

## Entwickeln

```sh
scripts/dev.sh        # baut die Oberfläche, startet auf localhost:8080, Anmeldung ohne OIDC
cargo test
```

`JO_DEV_LOGIN=1` schaltet die Anmeldung ab und gehört nie auf einen erreichbaren Server.

## Lizenz

[MIT](LICENSE). Die enthaltene Schrift [Manrope](https://github.com/sharanda/manrope) steht unter der SIL Open Font License 1.1.
