# AGENTS.md — awin-cli

`awin` reads an Awin publisher account through Awin's official Publisher API
(the legacy API at `https://api.awin.com`): accounts, programmes and their
details and commission groups, transactions, the advertiser performance
report, offers, Enhanced product feeds, and tracking links from the link
builder. Rust, on cli-common (`pk-cli-*`), pinned to a tag. Conforms to
piekstra-cli/1. It grows with the account: a new Awin endpoint becomes a
command here, and `awin api` covers the rest until then.

## Layout

| File | What it owns |
|---|---|
| `src/cli.rs` | The command tree |
| `src/main.rs` | Parse, run, map errors to exit codes; a clap error under `--json` becomes one JSON error document |
| `src/commands/mod.rs` | Dispatch and `Ctx`: config, the publisher to act as, the token, the transport, `AWIN_TEST_ROOT` |
| `src/commands/auth.rs` | `auth login\|status\|logout\|set-credential\|key`; login checks the token with `GET /accounts` before storing it |
| `src/commands/accounts.rs` | `accounts`, `accounts use` |
| `src/commands/programmes.rs` | `programmes`, `programme`, `commission-groups` |
| `src/commands/link.rs` | `link` (link builder, `--local`, `--dry-run`), `link-quota`, click-reference rules |
| `src/commands/transactions.rs` | The 31-day windows, pacing, de-duplication, exact totals |
| `src/commands/report.rs` | `report` and its per-currency totals |
| `src/commands/offers.rs` | `offers` (paged) and `feeds` |
| `src/commands/api.rs` | The passthrough; anything but GET asks first |
| `src/awin.rs` | Every endpoint: the request and the parser that turns Awin's answer into awin's rows |
| `src/client.rs` | The token header, https only, retries on 429 and 5xx, Awin's errors to exit codes |
| `src/range.rs` | `--since`/`--until` and the windows |
| `src/config.rs` | `publisher_id`, `timezone` (Awin's list), `region` |
| `src/store.rs` | The vault entry `api-token`: the one seam that knows where the token lives |
| `docs/api.md` | Every endpoint, how it answers, and the traps |

## Rules from the owner

- Awin's official API only. The README says "Unofficial; not affiliated with
  or endorsed by Awin."
- Create no account and join or leave no programme. Sign-up, the deposit,
  joining programmes and copying the token are the owner's.
- No write calls against the real account until the owner has a token in
  place and asks. The link builder changes nothing in the account, but it
  is still a POST: dogfood it with `--dry-run` or `--local` until then.
- No real publisher ids, tokens or amounts in any fixture, test, doc or
  commit; invented values only (`tests/fixtures/awin/README.md`).
- `ppr check` before each push, a `cr` review, merge once piekstra-dev
  approves. No release without the owner.

## Tests are offline, always

`cargo test` and `make verify` reach no Awin host and no keychain.
`AWIN_KEYCHAIN_SERVICE` makes the vault a test one under
`$XDG_CONFIG_HOME/awin/vault` with its key in a file; `AWIN_TEST_ROOT`
(honored only with it) points the API at the stub in `tests/support`, which
serves every endpoint from `tests/fixtures/awin` and records each request.
`tests/e2e.rs` drives the binary against it; `tests/fixture_shapes.rs` runs
each fixture through its parser; `tests/no_personal_data.rs` scans tracked
files and holds the fixtures to invented values. Each test gets its own
config directory, named with an atomic counter.

The fixtures are shaped from Awin's documentation and checked against
live answers from Awin's API, never captured. When a real answer
differs, change the fixture's shape (never copy its values) and
`docs/api.md` together.

## Awin

Read `docs/api.md` before changing a request. The traps:

- Transactions take at most 31 days a call; awin splits longer ranges.
- 20 calls a minute per user; Enhanced feeds 5 a minute.
- Offers live at `/publisher/{id}/promotions`, singular.
- The link builder can refuse with a `description` and no `url`, or with
  `{"destinationUrl": "deeplinkNotPermitted"}`.
- The quota's `limit` may be a string.
- An Enhanced feed's 200 can end in an error line: always read the last line.
- No API gives a programme's cookie length.
- Commission groups of a programme not joined answer 401
  `missing.relationship`: not a refused token.
- The feed download answers `Accept: application/json` with a 406.
- Awin answers plain http with a 401 instead of refusing it: the client
  sends only to https.

## Shipping

`make verify` is the gate and mirrors CI. Release by pushing a tag `v*`
matching `Cargo.toml`'s version (`.github/workflows/release.yml`), and only
with the owner. Install with `make install`, which signs the binary; run
`awin auth key` once after each new binary and answer its one dialog with Always Allow.
