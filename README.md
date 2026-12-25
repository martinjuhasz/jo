# Jo

Posteingang für alles, was Server und Agenten melden oder fragen. Eine PWA für einen Nutzer, ein Container, SQLite.

Stand: Durchstich. Es gibt Streams, Posteingang, alle Antwortarten, Warten auf die Antwort, Web Push, Absender-Token und die Anmeldung über OIDC. Es fehlen noch Verlauf, Webhook, Bild, Ändern einer Meldung, der Grafana-Adapter und die Verwaltung in der Oberfläche.

## Senden

```sh
curl -H "Authorization: Bearer $JO_TOKEN" \
  -d stream=agents -d title="Deploy fertig" \
  https://jo.juhasz.io/api/v1/messages
```

Frage stellen und bis zu fünf Minuten auf die Antwort warten:

```sh
curl -H "Authorization: Bearer $JO_TOKEN" \
  -d stream=agents -d title="media-arr neu starten?" \
  -d buttons="Nein,Neu starten!" -d expires_in=15m \
  "https://jo.juhasz.io/api/v1/messages?wait=300"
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

Felder als Formular oder als JSON. Weitere Aufrufe, alle mit demselben Token und nur für eigene Meldungen:

- `GET /api/v1/messages/{id}?wait=60` fragt den Stand ab oder wartet darauf
- `POST /api/v1/messages/{id}/resolve` meldet erledigt
- `DELETE /api/v1/messages/{id}` zieht zurück

## Absender

```sh
jo sender add t3-agent agents      # zeigt den Token ein einziges Mal
jo sender list
jo sender revoke t3-agent
```

Im Container: `docker exec jo jo sender add …`.

## Betrieb

| Variable | Bedeutung |
|---|---|
| `JO_BASE_URL` | öffentliche Adresse, z. B. `https://jo.juhasz.io` |
| `JO_DATA_DIR` | Ordner für `jo.db`, im Image `/data` |
| `JO_LISTEN` | Standard `0.0.0.0:8080` |
| `JO_OIDC_ISSUER`, `JO_OIDC_CLIENT_ID` | OIDC-Anbieter und öffentlicher Client (PKCE, ohne Secret), Rückruf `…/auth/callback` |

Wer sich als Erstes anmeldet, ist der Besitzer; jedes andere Konto wird danach abgewiesen.
Der VAPID-Schlüssel für Web Push entsteht beim ersten Start und liegt in der Datenbank.

## Entwickeln

```sh
scripts/dev.sh        # baut die Oberfläche, startet auf localhost:8080, Anmeldung ohne OIDC
cargo test
```
