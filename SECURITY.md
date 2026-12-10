# Security

## What awin keeps

| What | Where |
|---|---|
| The publisher id commands act as, the timezone and the report region | `~/.config/awin/config.json` (owner-only) |
| The Publisher API token | the vault entry `api-token` |
| The vault's key | the keychain, service `piekstra.awin`, account `vault-key` |

The vault is encrypted owner-only files under `~/.config/awin/vault/`
(cli-common's `pk_cli_auth::vault`). The token is read from standard input,
an environment variable named with `--from-env`, or a hidden prompt; never
from argv. `AWIN_TOKEN`, when set, is used for that run instead of the vault
and is never stored. Nothing secret goes into a log: `--verbose` prints each
request's method and path without its query.

## Where the token goes

Only to `https://api.awin.com`, as an `Authorization: Bearer` header, never
in a URL. Awin answers plain `http://` with a 401 instead of refusing it, so
the client refuses any address that is not https before the token is
attached. The HTTP client follows no redirect, so the header never reaches
another host. `awin api` takes a path, never a full URL. `awin link --local`
and `--dry-run` read no token at all.

## What awin changes at Awin

Nothing in the account. Its commands read, and `link` asks Awin's link
builder for a tracking link, which changes no setting. awin joins and leaves
no programme. `awin api` with a method other than GET asks first, and
without a terminal needs `--force`.

## Revoking

`awin auth logout` removes the token; `--forget` also removes the vault's
key and the settings. A token is revoked at Awin under Settings, User
settings, API credentials.

## Reporting

Report a vulnerability privately through GitHub's "Report a vulnerability"
on this repository.
