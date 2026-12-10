# awin-cli

`awin` reads an Awin publisher account from the command line, through
Awin's official Publisher API: the programmes you have joined and their
commission, tracking links, transactions, and clicks, sales and commission
per advertiser. Every command answers in plain text or, with `--json`, as one
JSON document.

Unofficial; not affiliated with or endorsed by Awin.

awin conforms to the piekstra-cli/1 spec shared by the
[cli-common](https://github.com/piekstra/cli-common) family: `--json`
everywhere, ISO dates on every date flag, fixed exit codes, the token only in
the OS keychain.

## Install

Rust 1.89 or later:

```sh
cargo install --git https://github.com/piekstra/awin-cli --locked
```

From a clone, `make install` does the same and, on macOS, signs the binary so
the keychain recognizes it from one build to the next. Once a release exists,
`awin self-update` replaces the binary with the latest one.

## Getting a publisher account and a token

These steps are the account owner's; awin creates no account and joins no
programme.

1. Sign up as a publisher at https://www.awin.com/us/publishers (region,
   promotional type and website as Awin asks).
2. Pay the refundable sign-up deposit that checks the card (Awin's US FAQ
   says $1, returned after the first sale or payment threshold).
3. Wait for Awin to approve the account.
4. Join the advertiser's programme from its profile page, e.g.
   https://ui.awin.com/merchant-profile/105457 for Divoom, and wait for the
   advertiser to accept.
5. In Awin, open Settings, User settings, API credentials, and create a
   Personal Access Token (or show the Classic token). Copy it.
6. Store it: `pbpaste | awin auth login --stdin`. awin checks it with Awin
   before storing it, and picks the publisher account if the token reaches
   one.
7. Run `awin auth key` once, with someone at the screen: macOS may ask
   whether `awin` may use its keychain item; answer Always Allow.
8. Check: `awin accounts`, then `awin programmes`.

The token never goes on the command line: `auth login` reads it from stdin
(or from an environment variable named with `--from-env`).

## Commands

| Command | What it does |
|---|---|
| `awin auth login --stdin` / `status [--check]` / `logout [--forget]` / `key` | Store, check and remove the token |
| `awin accounts` / `accounts use <ID>` | The accounts the token reaches; pick the publisher to act as |
| `awin programmes [--relationship joined\|pending\|suspended\|rejected\|notjoined\|any]` | Programmes by relationship (default `joined`); `--country`, `--name`, `--limit` |
| `awin programme <ADVERTISER_ID>` | Membership, commission, region, KPIs, and commission groups when joined |
| `awin commission-groups <ADVERTISER_ID>` | What each kind of sale pays |
| `awin link <ADVERTISER_ID> [URL] [--clickref REF] [--campaign NAME] [--shorten]` | A tracking link from Awin's link builder |
| `awin link-quota` | Short links left in the last 24 hours |
| `awin transactions [--since D] [--until D] [--status pending\|approved\|declined\|deleted]` | Sales and leads with their commission; ranges over 31 days are fetched 31 days at a time |
| `awin report [--since D] [--until D] [--region US]` | Clicks, sales and commission per advertiser |
| `awin offers [--type voucher\|promotion] [--advertiser ID]` | Promotions and voucher codes |
| `awin feeds <ADVERTISER_ID> [--locale en_US] [--search TEXT]` | Products in an advertiser's Enhanced feed |
| `awin api GET <PATH>` | One request with the token, for anything not covered yet |
| `awin config show\|set\|unset\|path` | `publisher_id`, `timezone` (default UTC), `region` (default US) |

Dates are `YYYY-MM-DD`. `--since` defaults to 30 days before `--until`, which
defaults to today (UTC).

## Tracking links for scripts

Text output is the link alone, so a shell can use it directly; `--json` gives
`{"schema": "tracking-link/v1", "url": ..., "short_url": ...}`.

```sh
awin link 105457 https://divoom.com/products/pixoo-64 --clickref tiktok-2026-12-10
link=$(awin link 105457 https://divoom.com/products/pixoo-64 --clickref ig-reel-3 --json | jq -r .url)
awin link 105457 --shorten                      # the advertiser's default page, as a tidd.ly link
awin link 105457 https://divoom.com/ --local    # no request: Awin's documented cread.php form
```

Click references are up to 50 lowercase letters, digits, `-`, `_` or `.`;
Awin reports them back on each sale, so one per post tells which post sold.
`--dry-run` shows the link builder request without sending it.

## What awin changes

Nothing at Awin. Every command reads, except `link`, which asks Awin's link
builder to make a tracking link and changes nothing in the account. `awin api`
asks before sending anything but GET, and needs `--force` when nothing can
ask; `--dry-run` shows the request instead.

## Output and exit codes

| Code | Meaning |
|---|---|
| 0 | Done |
| 2 | Bad arguments, or no publisher account chosen |
| 3 | No token, or Awin refused it (a 401 other than `missing.relationship`) or the account (403) |
| 4 | Not found, or no relationship with the advertiser (`missing.relationship`, which Awin sends with a 401 or a 404) |
| 5 | Awin failed or answered something unexpected |
| 6 | A write needs confirmation (`--force`) |

With `--json`, an error is one JSON document on stdout
(`{"error": {"code", "reason", "message", "remedy"}}`). Money is a string
decimal with its currency.

## Environment

| Variable | Use |
|---|---|
| `AWIN_TOKEN` | A token for this run, instead of the keychain's |
| `AWIN_ACCOUNT` | The publisher account, like `--account` |
| `AWIN_CONFIG` | Another config file |

`docs/api.md` records Awin's endpoints as awin uses them, with their traps.

## License

Copyright (C) 2026 Caleb Piekstra. Licensed under the GNU Affero General
Public License, version 3 only (AGPL-3.0-only); see LICENSE.
