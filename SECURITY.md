# Security

Please report vulnerabilities privately through
[GitHub's security advisories](https://github.com/martinjuhasz/jo/security/advisories/new),
not in a public issue. Only the latest release receives fixes.

When running Jo:

- Sign in right after the first start. The first account becomes the owner.
- Serve it over HTTPS only.
- Never set `JO_DEV_LOGIN` on a reachable server; it disables authentication.
