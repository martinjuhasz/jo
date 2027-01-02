# Changelog

## 0.5.0

- Questions with multiple choices have a button that selects or deselects all options
- Update dependency svelte to ^5.63.1

## 0.4.2

- Let Renovate merge dependency updates once the checks pass
- Update all non-major dependencies
- Update dependency @fontsource-variable/manrope to v6
- Update dependency node to v26
- Update Rust crate reqwest to 0.13.6

## 0.4.1

- Inbox: questions are a stack of large cards again, with "Later, next" and swiping to move on
- Inbox: everything else is listed below as compact rows, each with its own read button, under "Mark all read"
- Inbox: when nothing is open it shows a big card-shaped zero

## 0.4.0

- The web app is English first with a German translation; it follows the browser language and can be switched in the settings
- API error messages, CLI output and logs are in English
- **Breaking:** a message without choices is answered with the action `read` instead of `Gelesen`
- Push levels are stored as `loud`, `silent` and `off`; existing databases are migrated on start
- The routes are `/history` and `/settings`; new installations start with a `cameras` stream instead of `kameras`

## 0.3.0

- Incoming webhooks with a configurable mapping per sender, templates for Grafana and iosbackup
- `/api/v1/grafana` now uses the Grafana template: the text lists all labels, and a message that becomes `high` pushes again

## 0.2.7

First public release.

- MIT license, English documentation, container images for amd64 and arm64
- New installations start with a `kameras` stream instead of `katzen`; existing ones are unchanged

## 0.2.6

- Rename and delete push devices

## 0.2.5

- Inbox as a flat feed of cards with a button to mark everything as read

## 0.2.1 – 0.2.4

- Pull to refresh, tab bar in the detail view, new app icon, new empty inbox

## 0.2.0

- History, webhooks, images, `PATCH`, Grafana adapter, management in the app

## 0.1.0

- Messages, questions, waiting for the answer, Web Push, sender tokens, OIDC login
