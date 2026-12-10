# Awin's Publisher API, as awin uses it

Everything here comes from Awin's own documentation: help.awin.com (also
served as developer.awin.com), the success.awin.com articles, and the
Publisher API pages of the old wiki.awin.com, read through the Internet
Archive because they now redirect. Answers from api.awin.com with a valid
token checked the shapes; **live:** marks what they showed. Statements marked
**unconfirmed** are neither documented nor seen yet.

## Base, token, limits

| | |
|---|---|
| Base | `https://api.awin.com` (the "legacy" API: every endpoint below) |
| Token | `Authorization: Bearer <token>`. Awin's specs still list an `accessToken` query parameter; awin never uses it, so the token stays out of URLs and logs. |
| Token kinds | A Classic token (never expires) or a Personal Access Token (an expiry of your choosing, up to 50 per user). Both work on the legacy API. Made under Settings, User settings, API credentials. |
| Scope | The token is the user's: it reaches every account the user can see. `GET /accounts` lists them. |
| Rate | 20 calls a minute per user. Enhanced feed downloads: 5 a minute, never two at once for one advertiser. |
| https | Awin answers plain `http://` with a 401 instead of refusing it, so a token sent that way would travel in clear. The client refuses any URL that is not https (or http to this machine, for the tests). |

Awin added a second API generation in November 2026 under
`https://api.awin.com/public/v1/...` (partnerships, payments, tax profile,
transaction queries; Personal Access Tokens only; 5 calls a second; RFC 9457
errors; amounts and ids as strings). Transactions, reports, the link builder
and offers exist only on the legacy API, so awin uses the legacy API alone.

## Errors

| Status | What awin does |
|---|---|
| any, with code `missing.relationship` | Exit 4, with a remedy pointing at the programme's membership. Awin sends it with a 401 (commission groups) or a 404 (programme details), so it is read before the status. |
| 401 | Exit 3, `credential_refused`, with the login remedy |
| 403 | Exit 3, `forbidden`: the token cannot see that publisher or advertiser |
| 404 | Exit 4 |
| 400, 422 | Exit 5, `bad_request` |
| 429, 5xx | Retried up to 3 times, waiting `Retry-After` or 20 s per attempt (429) or 2^n s (5xx); a wait over 60 s gives up with exit 5 |

Legacy error bodies are not documented. Observed on 2026-12-10 without a
valid token:

```json
{"error":"unauthorized","description":"Full authentication is required to access this resource"}
{"error":"invalid_token","description":"Invalid access token"}
```

**Live**, with a valid token (the text as awin printed it, `code: message`):

| Status | Code and message | From |
|---|---|---|
| 401 | `missing.relationship: No relationship exists between publisherId … and advertiserId …` | commission groups of a programme not joined |
| 404 | `missing.relationship: No any relationship exists between publisherId … and advertiserId …` | programme details of an unknown advertiser |
| 400 | `input.validation: This endpoint only supports a date range of 31 days. Please adjust your startDate or endDate.` | transactions over 31 days |
| 400 | `type.mismatch: Wrong data type for parameter 'endDate'` | transactions with a date and no time |
| 406 | `exception: Not Acceptable (406 NOT_ACCEPTABLE)` | the feed download with `Accept: application/json` |

The field names of those bodies were not captured; the 401 bodies above
suggest `{"error", "description"}`. `awin api` now prints Awin's own body on
an error answer (in text mode), so the next call shows them. The 403 and 429
bodies are **unconfirmed**. The message reader takes `error`, `code` or
`title` as the code and `detail`, `description`, `message` or `errorMessage`
as the text, so the RFC 9457 shape of the new API reads too, and a body in
neither shape is printed field by field.

## Endpoints

### `GET /accounts` (`awin accounts`, `auth login`, `auth status --check`)

```json
{"userId": 3000001, "accounts": [{"accountId": 1000001, "accountName": "Example Publisher", "accountType": "publisher", "userRole": "userAdmin"}]}
```

`auth login` checks a new token with this call before storing it, and picks
the publisher when there is exactly one. Awin: account changes can take 10
minutes to reach the API.

### `GET /publishers/{id}/programmes` (`awin programmes`)

| Parameter | Values |
|---|---|
| `relationship` | `joined`, `pending`, `suspended`, `rejected`, `notjoined`; leaving it out lists every active, visible programme (`--relationship any`) |
| `countryCode` | ISO alpha-2 |
| `includeHidden` | `true`; "only works when no relationship is specified", so awin refuses it without `--relationship any` |

An array of `{id, name, displayUrl, clickThroughUrl, logoUrl, linkStatus,
currencyCode, primaryRegion {countryCode, name}, primarySector, status,
validDomains [{domain}], description}`. `status` is `active` or `hidden`, not
the relationship. **Live:** the shape matches, and `status` comes
capitalized (`"Active"`); awin prints it in lower case.

### `GET /publishers/{id}/programmedetails?advertiserId=` (`awin programme`)

`relationship` defaults to `joined` here and takes `any`; awin sends `any`,
so a programme you have not joined still answers.

```text
programmeInfo  {id, name, membershipStatus, currencyCode, primaryRegion, primarySector,
                deeplinkEnabled, linkStatus, displayUrl, clickThroughUrl, validDomains,
                description, logoUrl, trackingTransparency [string]}
commissionRange [{min, max, type: "percentage" | "amount"}]   amounts in the programme's currency
kpi            {epc, conversionRate, approvalPercentage, validationDays,
                averagePaymentTime (a string), awinIndex}      may be all null
```

**Live:** `membershipStatus` comes capitalized (`"Joined"`, `"Pending"`);
awin lowers it. `commissionRange` can be an empty array; `awin programme`
then shows no commission and says so.

**No Awin API gives the cookie length.** `awin programme` says so and links
the profile page, `https://ui.awin.com/merchant-profile/{advertiserId}`,
which shows it.

### `GET /publishers/{id}/commissiongroups?advertiserId=` (`awin commission-groups`, and `awin programme` when joined)

```json
{"advertiser": 2000001, "publisher": 1000001, "commissionGroups": [
  {"groupId": 5000001, "groupCode": "DEFAULT", "groupName": "Default Commission", "type": "percentage", "percentage": 5},
  {"groupId": 5000002, "groupCode": "LEAD", "groupName": "Newsletter sign-up", "type": "fix", "amount": 1, "currency": "USD"}]}
```

Answered for joined programmes; awin asks only when `programmedetails` says
`joined`. **Live:** for a programme not joined, Awin answers **401** with
`missing.relationship`, which awin reports as exit 4 rather than as a
refused token.

### `GET /publishers/{id}/transactions/` (`awin transactions`)

| Parameter | Format |
|---|---|
| `startDate`, `endDate` | `yyyy-MM-ddThh:mm:ss`, colons percent-encoded; **at most 31 days apart** |
| `timezone` | one of Awin's list (below); awin sends the `timezone` setting, default `UTC` |
| `dateType` | `transaction` (default), `validation`, `amendment` |
| `status` | `pending`, `approved`, `declined`, `deleted` |
| `advertiserId` | one id, or several comma-separated |

The path keeps its trailing slash. awin turns `--since`/`--until` into
consecutive windows of at most 31 days (`since T00:00:00` to `until
T23:59:59`), makes one call per window, and drops a transaction seen twice.
A range of 20 windows or more is spaced 3 s a call for the rate limit.

**Live:** the limit counts the dates' days apart, not hours: a window from
one day's 00:00:00 to the 23:59:59 of the day 31 days later (32 calendar
days) is answered; 62 and 366 days are refused with 400 `input.validation`.
awin's 31-calendar-day windows stay inside it. A date without its time is a 400 `type.mismatch`.
An empty window answers `[]`.

Amounts are JSON numbers inside `{amount, currency}` (`saleAmount`,
`commissionAmount`); awin prints them as string decimals and sums them
exactly. Fields read: `id, transactionDate, advertiserId, commissionStatus,
saleAmount, commissionAmount, clickRefs.clickRef, clickDate, validationDate,
type, declineReason, customerCountry, voucherCode, amended,
paidToPublisher`. The transaction fields and whether `timezone` shifts the
timestamps are **unconfirmed**: no transaction row has been seen live.

### `GET /publishers/{id}/reports/advertiser` (`awin report`)

`startDate`, `endDate` as `yyyy-MM-dd`; `region` is required (`AT AU BE BR BU
CA CH DE DK ES FI FR GB IE IT NL NO PL SE US`; awin sends the `region`
setting, default `US`); `timezone`; `dateType`. The wiki shows a bare array of

```text
advertiserId advertiserName publisherId publisherName region currency impressions clicks
pendingNo pendingValue pendingComm  confirmedNo confirmedValue confirmedComm
bonusNo bonusValue bonusComm  totalNo totalValue totalComm  declinedNo declinedValue declinedComm
```

with amounts as numbers. The current OpenAPI shows the array inside a
`{"body": [...]}` wrapper, which looks like a generator artifact; awin reads
both. **Live:** a bare array (`[]` when empty), and a 400-day range is
answered, so no 31-day limit applies here. The row fields are
**unconfirmed**: no row has been seen live. `total*` appears to
cover pending, confirmed and bonus, with declined apart (stated for the
campaign report only).

### `POST /publishers/{id}/linkbuilder/generate` (`awin link`)

```json
{"advertiserId": 2000001, "destinationUrl": "https://www.example.com/p", "parameters": {"campaign": "launch", "clickref": "tiktok-post-1"}, "shorten": false}
```

`destinationUrl` is optional (the advertiser's default page). `parameters`
also takes `clickref2` to `clickref6`. Answer: `{"url": "...", "shortUrl":
"https://tidd.ly/..."}` (the short link only with `shorten: true`).

**Live:** the link is `https://www.awin1.com/cread.php?awinmid=…&awinaffid=…`
followed by every parameter, empty ones included (`campaign=&clickref=…
&clickref2=` … `&clickref6=`), then `ued` and an undocumented `platform=pl`.
No `shortUrl` without `shorten`.

Traps:

- An advertiser that does not allow the link builder answers with
  `"description": "Unknown error! Please try again later!"` and no `url`; the
  status is **unconfirmed** (possibly 200). awin treats any answer without an
  http(s) `url` as a failure (exit 5) and names the text.
- `{"status": 400, "destinationUrl": "deeplinkNotPermitted"}`: the advertiser
  allows links to its default page only. awin's remedy says to leave out the
  destination.
- What the link builder answers when the short-link quota is used up is
  **unconfirmed**; awin notes a missing `shortUrl` and points at
  `awin link-quota`.

The link builder changes nothing in the account, so `awin link` asks no
confirmation; `--dry-run` shows the request without sending it.

`awin link --local` makes no request. It builds Awin's documented link:

```text
https://www.awin1.com/cread.php?awinmid=<advertiser>&awinaffid=<publisher>[&campaign=..][&clickref=..][&ued=<destination, percent-encoded once>]
```

Awin's rules for click references: up to 50 characters to show in full in
the Click Reference report, lowercase, and before `ued`. awin accepts
lowercase letters, digits, `-`, `_` and `.`, which sit inside Awin's approved
characters and need no escaping.

### `GET /publishers/{id}/linkbuilder/quota` (`awin link-quota`)

```json
{"shorten": {"publisherId": 1000001, "limit": 100, "usage": 7}}
```

Short links per 24 hours. The field table calls `publisherId` and `limit`
strings while the example shows numbers; awin reads both. **Live:** all
three are numbers.

### `POST /publisher/{id}/promotions` (`awin offers`)

The path says **`publisher`, singular**, unlike every other endpoint.

```json
{"filters": {"membership": "joined", "status": "active", "type": "all", "advertiserIds": [2000001], "regionCodes": ["US"]},
 "pagination": {"page": 1, "pageSize": 200}}
```

| Filter | Values |
|---|---|
| `membership` | `all` (Awin's default), `joined` (awin's default), `notJoined` |
| `status` | `active`, `expiringSoon` (next 7 days), `upcoming` |
| `type` | `promotion`, `voucher`, `all` |
| `regionCodes` | upper-case ISO alpha-2 |
| `exclusiveOnly`, `updatedSince` | not used yet |

`pageSize` is 10 to 200. Answer: `{"data": [...], "pagination": {"page",
"pageSize", "total"}}`; each offer has `promotionId, type, advertiser {id,
name, joined}, title, description, terms, startDate, endDate, url,
urlTracking, regions {all, list [{countryCode}]}, voucher {code, exclusive}`.
The docs disagree on the date format (`YYYY-MM-DD` in 2022,
`YYYY-MM-DDT00:00:00.000` now). **Live:** neither:
`"2026-12-01T00:00:00+00:00"` (an example, not a real offer), with an offset, for `startDate`, `endDate` and
`dateAdded`; awin keeps the date part. Each offer also carries `status` and
`categories`, and a promotion with no voucher has no `voucher` key. Offers
of a programme not yet joined are listed with `membership: all`.

### `GET /publishers/{id}/awinfeeds/download/{advertiser}-retail-{locale}.jsonl` (`awin feeds`)

Enhanced (Google-format) feeds, with the same bearer token. Only the
`retail` vertical exists. One product per line, in sections: `meta
{advertiser_id, advertiser_name}`, `product_basic {id, title, link,
image_link, aw_deep_link}`, `price_and_availability {price, sale_price,
availability}` (prices are strings such as `"99.00 USD"`),
`product_identifiers {brand, gtin}`.

Traps:

- **Live:** `Accept: application/json` is answered with **406** Not
  Acceptable. Awin's own example sends curl's default, `*/*`, and so does
  awin. A feed download with that header is **unconfirmed**: the first try
  was the 406.
- A 200 only means the download started. **Check the last line**: if it is
  `{"error": 500, "message": "..."}`, the feed is incomplete. awin reports
  that as the warning `incomplete-feed` and returns what came before it.
- 404 `{"message": "Locale not found"}` for a locale the advertiser has no
  feed in.
- No endpoint lists the enhanced feeds (one is mentioned, never documented).

The older CSV feed list (`ui.awin.com/productdata-darwin-download/...`, until
mid-2026 `productdata.awin.com/datafeed/list/apikey/{key}`) needs a separate
data feed key, found in a Create-a-Feed download link, not the API token.
awin does not support it.

## Timezones

`UTC`, `Europe/London`, `Europe/Dublin`, `Europe/Paris`, `Europe/Berlin`,
`Europe/Helsinki`, `US/Eastern`, `US/Central`, `US/Mountain`, `US/Pacific`,
`Canada/Eastern`, `Canada/Central`, `Canada/Mountain`, `Canada/Pacific`,
`America/Sao_Paulo`, `Australia/Sydney`, spelled exactly so.
`awin config set timezone` accepts any case and stores Awin's spelling.

## Sources

- https://help.awin.com/apidocs/introduction-to-awins-apis (base, limits)
- https://help.awin.com/apidocs/api-authentication (tokens)
- https://help.awin.com/apidocs/response-codes
- https://help.awin.com/apidocs/get-program-information
- https://help.awin.com/apidocs/get-program-information-details-for-publisher
- https://help.awin.com/apidocs/gets-an-array-of-commission-groups-for-an-advertiser
- https://help.awin.com/apidocs/returns-a-list-of-transactions-for-a-given-publisher
- https://help.awin.com/apidocs/get-advertiser-performance-report
- https://help.awin.com/apidocs/generatelink, https://help.awin.com/apidocs/quota
- https://help.awin.com/apidocs/promotions
- https://help.awin.com/apidocs/retail-publisher-productapidocumentation-1
- https://help.awin.com/apidocs/timezones
- wiki.awin.com Publisher API pages, through web.archive.org (response examples)
