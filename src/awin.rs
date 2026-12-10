//! Awin's Publisher API: the endpoints awin calls, and their answers turned
//! into this CLI's DTOs. `docs/api.md` records each endpoint and its traps.
//!
//! Every function takes a [`Client`] over any transport, so the unit tests
//! run them against invented answers shaped like Awin's documented ones.

use pk_cli_core::transport::Transport;
use pk_cli_core::{CliError, Money};
use serde_json::{json, Map, Value};

use crate::client::Client;
use crate::range::DateRange;

/// An account the token reaches (`GET /accounts`).
#[derive(Debug, Clone, PartialEq)]
pub struct Account {
    pub account_id: u64,
    pub name: String,
    pub account_type: String,
    pub user_role: String,
}

impl Account {
    pub fn is_publisher(&self) -> bool {
        self.account_type.eq_ignore_ascii_case("publisher")
    }

    pub fn to_json(&self) -> Value {
        json!({
            "account_id": self.account_id,
            "name": self.name,
            "type": self.account_type,
            "user_role": self.user_role,
        })
    }
}

/// `GET /accounts`: `{"userId", "accounts": [{"accountId", "accountName",
/// "accountType", "userRole"}]}`.
pub fn accounts<T: Transport>(c: &Client<'_, T>) -> Result<Vec<Account>, CliError> {
    let v = c.get("/accounts", &[])?;
    parse_accounts(&v)
}

pub fn parse_accounts(v: &Value) -> Result<Vec<Account>, CliError> {
    let list = v["accounts"]
        .as_array()
        .ok_or_else(|| changed("GET /accounts", "has no `accounts` list"))?;
    list.iter()
        .map(|a| {
            Ok(Account {
                account_id: a["accountId"].as_u64().ok_or_else(|| {
                    changed("GET /accounts", "has an account without `accountId`")
                })?,
                name: text(&a["accountName"]),
                account_type: text(&a["accountType"]),
                user_role: text(&a["userRole"]),
            })
        })
        .collect()
}

/// `GET /publishers/{id}/programmes`: an array of programmes. `relationship`
/// `None` lists the whole directory (Awin's `includeHidden` works only then).
pub fn programmes<T: Transport>(
    c: &Client<'_, T>,
    publisher: u64,
    relationship: Option<&str>,
    country: Option<&str>,
    include_hidden: bool,
) -> Result<Vec<Value>, CliError> {
    let mut q: Vec<(&str, String)> = Vec::new();
    if let Some(r) = relationship {
        q.push(("relationship", r.to_string()));
    }
    if let Some(cc) = country {
        q.push(("countryCode", cc.to_string()));
    }
    if include_hidden {
        q.push(("includeHidden", "true".into()));
    }
    let v = c.get(&format!("/publishers/{publisher}/programmes"), &q)?;
    let list = array(&v, "GET programmes")?;
    Ok(list
        .iter()
        .map(|p| programme_row(p, relationship))
        .collect())
}

/// One programme from the list, as `programme-list/v1` carries it.
pub fn programme_row(p: &Value, relationship: Option<&str>) -> Value {
    let mut o = Map::new();
    put(&mut o, "advertiser_id", p["id"].clone());
    put(&mut o, "name", p["name"].clone());
    if let Some(r) = relationship {
        o.insert("relationship".into(), r.into());
    }
    // Awin capitalizes it ("Active"); awin's values are lower case.
    put(
        &mut o,
        "status",
        p["status"]
            .as_str()
            .map(|x| Value::from(x.to_lowercase()))
            .unwrap_or(Value::Null),
    );
    put(&mut o, "region", p["primaryRegion"]["countryCode"].clone());
    put(&mut o, "currency", p["currencyCode"].clone());
    put(&mut o, "sector", p["primarySector"].clone());
    put(&mut o, "display_url", p["displayUrl"].clone());
    put(&mut o, "link_status", p["linkStatus"].clone());
    put(&mut o, "domains", domains(&p["validDomains"]));
    Value::Object(o)
}

/// `GET /publishers/{id}/programmedetails?advertiserId=…&relationship=any`:
/// `{"programmeInfo", "kpi", "commissionRange"}`. `any` answers for a
/// programme in any state, so a programme not joined yet still reads.
pub fn programme_details<T: Transport>(
    c: &Client<'_, T>,
    publisher: u64,
    advertiser: u64,
) -> Result<Value, CliError> {
    let v = c.get(
        &format!("/publishers/{publisher}/programmedetails"),
        &[
            ("advertiserId", advertiser.to_string()),
            ("relationship", "any".into()),
        ],
    )?;
    parse_programme_details(&v, advertiser)
}

pub fn parse_programme_details(v: &Value, advertiser: u64) -> Result<Value, CliError> {
    let info = &v["programmeInfo"];
    if !info.is_object() {
        return Err(changed("GET programmedetails", "has no `programmeInfo`"));
    }
    let currency = info["currencyCode"].as_str().unwrap_or("").to_string();
    let mut o = Map::new();
    put(&mut o, "advertiser_id", info["id"].clone());
    if o.get("advertiser_id").is_none() {
        o.insert("advertiser_id".into(), advertiser.into());
    }
    put(&mut o, "name", info["name"].clone());
    put(
        &mut o,
        "membership",
        info["membershipStatus"]
            .as_str()
            .map(|s| Value::from(s.to_ascii_lowercase()))
            .unwrap_or(Value::Null),
    );
    put(
        &mut o,
        "commission",
        commission_range(&v["commissionRange"], &currency),
    );
    put(
        &mut o,
        "region",
        info["primaryRegion"]["countryCode"].clone(),
    );
    put(&mut o, "region_name", info["primaryRegion"]["name"].clone());
    put(&mut o, "currency", info["currencyCode"].clone());
    put(&mut o, "sector", info["primarySector"].clone());
    put(&mut o, "deeplink_enabled", info["deeplinkEnabled"].clone());
    put(&mut o, "link_status", info["linkStatus"].clone());
    put(&mut o, "display_url", info["displayUrl"].clone());
    put(&mut o, "click_through_url", info["clickThroughUrl"].clone());
    put(&mut o, "domains", domains(&info["validDomains"]));
    put(&mut o, "tracking", info["trackingTransparency"].clone());
    let kpi = &v["kpi"];
    if kpi.is_object() {
        let mut k = Map::new();
        put(&mut k, "epc", kpi["epc"].clone());
        put(&mut k, "conversion_rate", kpi["conversionRate"].clone());
        put(
            &mut k,
            "approval_percentage",
            kpi["approvalPercentage"].clone(),
        );
        put(&mut k, "validation_days", kpi["validationDays"].clone());
        put(
            &mut k,
            "average_payment_time",
            kpi["averagePaymentTime"].clone(),
        );
        put(&mut k, "awin_index", kpi["awinIndex"].clone());
        if !k.is_empty() {
            o.insert("kpi".into(), Value::Object(k));
        }
    }
    put(&mut o, "description", info["description"].clone());
    o.insert(
        "profile_url".into(),
        format!("https://ui.awin.com/merchant-profile/{advertiser}").into(),
    );
    Ok(Value::Object(o))
}

/// `commissionRange`: `[{"min", "max", "type"}]`, a percentage or an amount
/// in the programme's currency, as text people read ("5%", "3-8%",
/// "1.00 USD").
fn commission_range(v: &Value, currency: &str) -> Value {
    let Some(list) = v.as_array() else {
        return Value::Null;
    };
    let parts: Vec<Value> = list
        .iter()
        .filter_map(|r| {
            let min = decimal(&r["min"])?;
            let max = decimal(&r["max"]).unwrap_or_else(|| min.clone());
            let span = if min == max {
                min
            } else {
                format!("{min}-{max}")
            };
            Some(match r["type"].as_str().unwrap_or("") {
                t if t.eq_ignore_ascii_case("percentage") => format!("{span}%"),
                _ if currency.is_empty() => span,
                _ => format!("{span} {currency}"),
            })
        })
        .map(Value::from)
        .collect();
    if parts.is_empty() {
        Value::Null
    } else {
        Value::Array(parts)
    }
}

/// `GET /publishers/{id}/commissiongroups?advertiserId=…`:
/// `{"advertiser", "publisher", "commissionGroups": [{"groupId",
/// "groupCode", "groupName", "type", "percentage" | "amount", "currency"}]}`.
pub fn commission_groups<T: Transport>(
    c: &Client<'_, T>,
    publisher: u64,
    advertiser: u64,
) -> Result<Vec<Value>, CliError> {
    let v = c.get(
        &format!("/publishers/{publisher}/commissiongroups"),
        &[("advertiserId", advertiser.to_string())],
    )?;
    parse_commission_groups(&v)
}

pub fn parse_commission_groups(v: &Value) -> Result<Vec<Value>, CliError> {
    let list = v["commissionGroups"]
        .as_array()
        .ok_or_else(|| changed("GET commissiongroups", "has no `commissionGroups`"))?;
    Ok(list
        .iter()
        .map(|g| {
            let mut o = Map::new();
            put(&mut o, "group_id", g["groupId"].clone());
            put(&mut o, "code", g["groupCode"].clone());
            put(&mut o, "name", g["groupName"].clone());
            put(&mut o, "type", g["type"].clone());
            let rate = match g["type"].as_str() {
                Some(t) if t.eq_ignore_ascii_case("percentage") => {
                    decimal(&g["percentage"]).map(|p| format!("{p}%"))
                }
                _ => decimal(&g["amount"]).map(|a| match g["currency"].as_str() {
                    Some(cur) => format!("{} {cur}", money_text(&a)),
                    None => money_text(&a),
                }),
            };
            put(&mut o, "rate", rate.map(Value::from).unwrap_or(Value::Null));
            put(&mut o, "percentage", g["percentage"].clone());
            if let Some(m) = money(&g["amount"], g["currency"].as_str()) {
                o.insert("amount".into(), money_json(&m));
            }
            Value::Object(o)
        })
        .collect())
}

/// The filters of one transactions call.
#[derive(Debug, Clone, Default)]
pub struct TxQuery {
    pub timezone: String,
    pub date_type: String,
    pub status: Option<String>,
    pub advertiser: Option<u64>,
}

/// `GET /publishers/{id}/transactions/` for one window of at most 31 days:
/// `startDate`/`endDate` as `yyyy-MM-ddThh:mm:ss` in `timezone`.
pub fn transactions<T: Transport>(
    c: &Client<'_, T>,
    publisher: u64,
    window: &DateRange,
    q: &TxQuery,
) -> Result<Vec<Value>, CliError> {
    let mut query: Vec<(&str, String)> = vec![
        ("startDate", format!("{}T00:00:00", window.since_iso())),
        ("endDate", format!("{}T23:59:59", window.until_iso())),
        ("timezone", q.timezone.clone()),
        ("dateType", q.date_type.clone()),
    ];
    if let Some(s) = &q.status {
        query.push(("status", s.clone()));
    }
    if let Some(a) = q.advertiser {
        query.push(("advertiserId", a.to_string()));
    }
    let v = c.get(&format!("/publishers/{publisher}/transactions/"), &query)?;
    let list = array(&v, "GET transactions")?;
    Ok(list.iter().map(transaction_row).collect())
}

/// One transaction, as `transaction-list/v1` carries it.
pub fn transaction_row(t: &Value) -> Value {
    let mut o = Map::new();
    put(&mut o, "id", t["id"].clone());
    put(&mut o, "date", t["transactionDate"].clone());
    put(&mut o, "advertiser_id", t["advertiserId"].clone());
    put(&mut o, "status", t["commissionStatus"].clone());
    if let Some(m) = money_obj(&t["saleAmount"]) {
        o.insert("sale".into(), money_json(&m));
    }
    if let Some(m) = money_obj(&t["commissionAmount"]) {
        o.insert("commission".into(), money_json(&m));
    }
    put(&mut o, "clickref", t["clickRefs"]["clickRef"].clone());
    put(&mut o, "click_date", t["clickDate"].clone());
    put(&mut o, "validation_date", t["validationDate"].clone());
    put(&mut o, "type", t["type"].clone());
    put(&mut o, "decline_reason", t["declineReason"].clone());
    put(&mut o, "customer_country", t["customerCountry"].clone());
    put(&mut o, "voucher_code", t["voucherCode"].clone());
    put(&mut o, "amended", t["amended"].clone());
    put(&mut o, "paid", t["paidToPublisher"].clone());
    Value::Object(o)
}

/// The filters of the performance report.
#[derive(Debug, Clone, Default)]
pub struct ReportQuery {
    pub region: String,
    pub timezone: String,
    pub date_type: String,
}

/// `GET /publishers/{id}/reports/advertiser`: one row per advertiser, with
/// `startDate`/`endDate` as `yyyy-MM-dd`.
pub fn advertiser_report<T: Transport>(
    c: &Client<'_, T>,
    publisher: u64,
    range: &DateRange,
    q: &ReportQuery,
) -> Result<Vec<Value>, CliError> {
    let v = c.get(
        &format!("/publishers/{publisher}/reports/advertiser"),
        &[
            ("startDate", range.since_iso()),
            ("endDate", range.until_iso()),
            ("region", q.region.clone()),
            ("timezone", q.timezone.clone()),
            ("dateType", q.date_type.clone()),
        ],
    )?;
    // The OpenAPI page describes a `{"body", "statusCode"}` wrapper; the
    // worked example is a bare array. Both are read.
    let rows = match (&v, &v["body"]) {
        (Value::Array(a), _) => a.clone(),
        (_, Value::Array(a)) => a.clone(),
        _ => return Err(changed("GET reports/advertiser", "is not a list of rows")),
    };
    Ok(rows.iter().map(report_row).collect())
}

/// One advertiser's row, as `advertiser-report/v1` carries it.
pub fn report_row(r: &Value) -> Value {
    let cur = r["currency"].as_str();
    let mut o = Map::new();
    put(&mut o, "advertiser_id", r["advertiserId"].clone());
    put(&mut o, "advertiser", r["advertiserName"].clone());
    put(&mut o, "region", r["region"].clone());
    put(&mut o, "currency", r["currency"].clone());
    put(&mut o, "impressions", r["impressions"].clone());
    put(&mut o, "clicks", r["clicks"].clone());
    put(&mut o, "sales", r["totalNo"].clone());
    for (key, field) in [("sale_value", "totalValue"), ("commission", "totalComm")] {
        if let Some(m) = money(&r[field], cur) {
            o.insert(key.into(), money_json(&m));
        }
    }
    for (state, prefix) in [
        ("pending", "pending"),
        ("confirmed", "confirmed"),
        ("declined", "declined"),
        ("bonus", "bonus"),
    ] {
        put(
            &mut o,
            &format!("{state}_sales"),
            r[format!("{prefix}No")].clone(),
        );
        if let Some(m) = money(&r[format!("{prefix}Comm")], cur) {
            o.insert(format!("{state}_commission"), money_json(&m));
        }
    }
    Value::Object(o)
}

/// `POST /publishers/{id}/linkbuilder/generate`'s body.
pub fn link_body(
    advertiser: u64,
    destination: Option<&str>,
    clickref: Option<&str>,
    campaign: Option<&str>,
    shorten: bool,
) -> Value {
    let mut body = json!({"advertiserId": advertiser});
    // Without `destinationUrl` Awin uses the advertiser's default page.
    if let Some(d) = destination {
        body["destinationUrl"] = d.into();
    }
    body["shorten"] = shorten.into();
    let mut params = Map::new();
    if let Some(c) = campaign {
        params.insert("campaign".into(), c.into());
    }
    if let Some(r) = clickref {
        params.insert("clickref".into(), r.into());
    }
    if !params.is_empty() {
        body["parameters"] = Value::Object(params);
    }
    body
}

/// A tracking link from Awin's link builder: `{"url", "shortUrl"}`.
pub fn generate_link<T: Transport>(
    c: &Client<'_, T>,
    publisher: u64,
    body: &Value,
) -> Result<(String, Option<String>), CliError> {
    let v = c
        .post_json(
            &format!("/publishers/{publisher}/linkbuilder/generate"),
            &[],
            body,
        )
        .map_err(|e| {
            if e.message().contains("deeplinkNotPermitted") {
                e.with_remedy(
                    "this advertiser allows links to its default page only: leave out the \
                     destination",
                )
            } else {
                e
            }
        })?;
    parse_link(&v)
}

pub fn parse_link(v: &Value) -> Result<(String, Option<String>), CliError> {
    match v["url"]
        .as_str()
        .filter(|u| u.starts_with("https://") || u.starts_with("http://"))
    {
        Some(url) => Ok((
            url.to_string(),
            v["shortUrl"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_string),
        )),
        None => {
            // Awin answers some refusals with a 200 and a `description`.
            let said = v["description"]
                .as_str()
                .unwrap_or("no `url` in the answer");
            Err(CliError::Upstream(format!(
                "Awin's link builder made no link ({})",
                crate::client::printable(said, 200)
            ))
            .with_remedy(
                "some advertisers do not allow the link builder; check the programme is joined \
                 (`awin programme <ID>`), or build the link in Awin's documented form with \
                 `awin link --local`",
            ))
        }
    }
}

/// `GET /publishers/{id}/linkbuilder/quota`: `{"shorten": {"publisherId",
/// "limit", "usage"}}`, short links per 24 hours.
pub fn link_quota<T: Transport>(c: &Client<'_, T>, publisher: u64) -> Result<Value, CliError> {
    let v = c.get(&format!("/publishers/{publisher}/linkbuilder/quota"), &[])?;
    parse_quota(&v, publisher)
}

pub fn parse_quota(v: &Value, publisher: u64) -> Result<Value, CliError> {
    let s = &v["shorten"];
    if !s.is_object() {
        return Err(changed("GET linkbuilder/quota", "has no `shorten`"));
    }
    // `limit` is documented as a string, `usage` as a number.
    let num = |x: &Value| {
        x.as_u64()
            .or_else(|| x.as_str().and_then(|s| s.trim().parse().ok()))
    };
    let limit = num(&s["limit"]);
    let usage = num(&s["usage"]);
    let mut o = Map::new();
    o.insert("publisher_id".into(), publisher.into());
    put(
        &mut o,
        "limit",
        limit.map(Value::from).unwrap_or(Value::Null),
    );
    put(
        &mut o,
        "used",
        usage.map(Value::from).unwrap_or(Value::Null),
    );
    if let (Some(l), Some(u)) = (limit, usage) {
        o.insert("remaining".into(), l.saturating_sub(u).into());
    }
    Ok(Value::Object(o))
}

/// The filters of one offers call (`POST /publisher/{id}/promotions`; the
/// path's `publisher` is singular).
pub fn offers_body(
    advertisers: &[u64],
    membership: &str,
    status: &str,
    offer_type: &str,
    region: Option<&str>,
    page: u32,
    page_size: u32,
) -> Value {
    let mut filters = json!({
        "membership": membership,
        "status": status,
        "type": offer_type,
    });
    if !advertisers.is_empty() {
        filters["advertiserIds"] = json!(advertisers);
    }
    if let Some(r) = region {
        filters["regionCodes"] = json!([r]);
    }
    json!({"filters": filters, "pagination": {"page": page, "pageSize": page_size}})
}

/// One page of offers: the rows and Awin's `pagination.total`.
pub fn offers_page<T: Transport>(
    c: &Client<'_, T>,
    publisher: u64,
    body: &Value,
) -> Result<(Vec<Value>, Option<u64>), CliError> {
    let v = c.post_json(&format!("/publisher/{publisher}/promotions"), &[], body)?;
    parse_offers(&v)
}

pub fn parse_offers(v: &Value) -> Result<(Vec<Value>, Option<u64>), CliError> {
    let list = v["data"]
        .as_array()
        .ok_or_else(|| changed("POST promotions", "has no `data` list"))?;
    Ok((
        list.iter().map(offer_row).collect(),
        v["pagination"]["total"].as_u64(),
    ))
}

fn offer_row(p: &Value) -> Value {
    let mut o = Map::new();
    put(&mut o, "offer_id", p["promotionId"].clone());
    put(&mut o, "type", p["type"].clone());
    put(&mut o, "advertiser_id", p["advertiser"]["id"].clone());
    put(&mut o, "advertiser", p["advertiser"]["name"].clone());
    put(&mut o, "joined", p["advertiser"]["joined"].clone());
    put(&mut o, "title", p["title"].clone());
    put(&mut o, "starts", date_part(&p["startDate"]));
    put(&mut o, "ends", date_part(&p["endDate"]));
    put(&mut o, "code", p["voucher"]["code"].clone());
    put(&mut o, "exclusive", p["voucher"]["exclusive"].clone());
    put(&mut o, "regions", regions(&p["regions"]));
    put(&mut o, "url", p["url"].clone());
    put(&mut o, "tracking_url", p["urlTracking"].clone());
    put(&mut o, "description", p["description"].clone());
    put(&mut o, "terms", p["terms"].clone());
    Value::Object(o)
}

/// `regions`: `{"all": true}` or `{"all": false, "list": [{"countryCode"}]}`.
fn regions(v: &Value) -> Value {
    if v["all"] == true {
        return Value::from("all");
    }
    let codes: Vec<&str> = v["list"]
        .as_array()
        .map(|l| l.iter().filter_map(|r| r["countryCode"].as_str()).collect())
        .unwrap_or_default();
    if codes.is_empty() {
        Value::Null
    } else {
        Value::from(codes.join(","))
    }
}

/// The Enhanced (Google format) feed of one advertiser:
/// `GET /publishers/{id}/awinfeeds/download/{advertiser}-retail-{locale}.jsonl`,
/// one product per line, the fields in sections (`product_basic`,
/// `price_and_availability`, `product_identifiers`, ...). A feed whose last
/// line is an error object did not finish.
pub fn feed<T: Transport>(
    c: &Client<'_, T>,
    publisher: u64,
    advertiser: u64,
    locale: &str,
) -> Result<FeedRead, CliError> {
    let url = c.url(&format!(
        "/publishers/{publisher}/awinfeeds/download/{advertiser}-retail-{locale}.jsonl"
    ));
    // JSON Lines: Awin answers `Accept: application/json` here with a 406.
    let resp =
        c.send(|| pk_cli_core::transport::HttpRequest::get(url.clone()).header("Accept", "*/*"))?;
    Ok(parse_feed(&resp.body))
}

/// What a feed download gave: the products, and the error its last line
/// carried when the download stopped early.
#[derive(Debug, Default)]
pub struct FeedRead {
    pub products: Vec<Value>,
    pub incomplete: Option<String>,
    pub unreadable_lines: usize,
}

pub fn parse_feed(body: &str) -> FeedRead {
    let mut out = FeedRead::default();
    let lines: Vec<&str> = body.lines().filter(|l| !l.trim().is_empty()).collect();
    for (i, line) in lines.iter().enumerate() {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            out.unreadable_lines += 1;
            continue;
        };
        let last = i + 1 == lines.len();
        if last && v.get("error").is_some() && v.get("product_basic").is_none() {
            out.incomplete = Some(crate::client::printable(
                v["message"].as_str().unwrap_or("an error on the last line"),
                200,
            ));
            continue;
        }
        out.products.push(product_row(&v));
    }
    out
}

/// A field from a product's sections, or from the top level for a flat line.
fn field<'a>(p: &'a Value, section: &str, name: &str) -> &'a Value {
    match &p[section][name] {
        Value::Null => &p[name],
        v => v,
    }
}

fn product_row(p: &Value) -> Value {
    let mut o = Map::new();
    put(&mut o, "id", field(p, "product_basic", "id").clone());
    put(&mut o, "title", field(p, "product_basic", "title").clone());
    put(
        &mut o,
        "price",
        field(p, "price_and_availability", "price").clone(),
    );
    put(
        &mut o,
        "sale_price",
        field(p, "price_and_availability", "sale_price").clone(),
    );
    put(
        &mut o,
        "availability",
        field(p, "price_and_availability", "availability").clone(),
    );
    put(
        &mut o,
        "brand",
        field(p, "product_identifiers", "brand").clone(),
    );
    put(
        &mut o,
        "gtin",
        field(p, "product_identifiers", "gtin").clone(),
    );
    put(&mut o, "link", field(p, "product_basic", "link").clone());
    put(
        &mut o,
        "tracking_link",
        field(p, "product_basic", "aw_deep_link").clone(),
    );
    put(&mut o, "advertiser", p["meta"]["advertiser_name"].clone());
    Value::Object(o)
}

// ---- helpers ------------------------------------------------------------

/// Insert `v` unless it is null, an empty string or an empty array: the
/// family omits unknown fields rather than emitting null.
fn put(o: &mut Map<String, Value>, key: &str, v: Value) {
    let empty = match &v {
        Value::Null => true,
        Value::String(s) => s.trim().is_empty(),
        Value::Array(a) => a.is_empty(),
        _ => false,
    };
    if !empty {
        o.insert(key.into(), v);
    }
}

fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn array<'a>(v: &'a Value, what: &str) -> Result<&'a Vec<Value>, CliError> {
    v.as_array().ok_or_else(|| changed(what, "is not a list"))
}

/// `validDomains`: `[{"domain"}]` as a list of strings.
fn domains(v: &Value) -> Value {
    let list: Vec<Value> = v
        .as_array()
        .map(|l| {
            l.iter()
                .filter_map(|d| d["domain"].as_str().map(Value::from))
                .collect()
        })
        .unwrap_or_default();
    Value::Array(list)
}

/// The date of an Awin timestamp (`2026-01-02T00:00:00.000` → `2026-01-02`).
fn date_part(v: &Value) -> Value {
    match v.as_str() {
        Some(s) if s.len() >= 10 => Value::from(&s[..10]),
        _ => v.clone(),
    }
}

fn changed(what: &str, how: &str) -> CliError {
    CliError::Upstream(format!(
        "Awin's answer to {what} {how}; its API may have changed (docs/api.md)"
    ))
}

/// A JSON number as a decimal string, from its own digits (no float
/// arithmetic): `5.59` → `5.59`, `100` → `100`, `100.0` → `100`.
pub fn decimal(v: &Value) -> Option<String> {
    let raw = match v {
        Value::Number(n) => n.to_string(),
        Value::String(s) if !s.trim().is_empty() => s.trim().to_string(),
        _ => return None,
    };
    if raw.contains(['e', 'E']) {
        let f: f64 = raw.parse().ok()?;
        return Some(trim_zeros(&format!("{f:.6}")));
    }
    raw.parse::<f64>().ok()?;
    Some(trim_zeros(&raw))
}

fn trim_zeros(s: &str) -> String {
    match s.split_once('.') {
        Some((int, frac)) => {
            let frac = frac.trim_end_matches('0');
            if frac.is_empty() {
                int.to_string()
            } else {
                format!("{int}.{frac}")
            }
        }
        None => s.to_string(),
    }
}

/// A decimal string with at least two decimals, as money is written.
pub fn money_text(dec: &str) -> String {
    match dec.split_once('.') {
        Some((int, frac)) if frac.len() >= 2 => format!("{int}.{frac}"),
        Some((int, frac)) => format!("{int}.{frac:0<2}"),
        None => format!("{dec}.00"),
    }
}

/// A number and its currency as `Money`.
pub fn money(v: &Value, currency: Option<&str>) -> Option<Money> {
    let amount = decimal(v)?;
    Some(Money {
        amount: money_text(&amount),
        currency: currency.unwrap_or("").to_string(),
    })
}

/// `{"amount": 5.59, "currency": "GBP"}` as `Money`.
fn money_obj(v: &Value) -> Option<Money> {
    money(&v["amount"], v["currency"].as_str())
}

pub fn money_json(m: &Money) -> Value {
    json!({"amount": m.amount, "currency": m.currency})
}

/// Exact sums of decimal amounts, in millionths.
pub fn micros(dec: &str) -> Option<i128> {
    let (neg, digits) = match dec.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, dec),
    };
    let (int, frac) = digits.split_once('.').unwrap_or((digits, ""));
    if frac.len() > 6 || int.is_empty() && frac.is_empty() {
        return None;
    }
    let int: i128 = if int.is_empty() { 0 } else { int.parse().ok()? };
    let frac: i128 = format!("{frac:0<6}").parse().ok()?;
    let n = int * 1_000_000 + frac;
    Some(if neg { -n } else { n })
}

/// Millionths back to a money string with at least two decimals.
pub fn from_micros(n: i128) -> String {
    let sign = if n < 0 { "-" } else { "" };
    let n = n.abs();
    let int = n / 1_000_000;
    let frac = format!("{:06}", n % 1_000_000);
    money_text(&trim_zeros(&format!("{sign}{int}.{frac}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimals_keep_their_digits() {
        assert_eq!(decimal(&json!(5.59)).unwrap(), "5.59");
        assert_eq!(decimal(&json!(100)).unwrap(), "100");
        assert_eq!(decimal(&json!(100.0)).unwrap(), "100");
        assert_eq!(decimal(&json!(0.1)).unwrap(), "0.1");
        assert_eq!(decimal(&json!("12.50")).unwrap(), "12.5");
        assert_eq!(decimal(&json!(1e-7)).unwrap(), "0");
        assert!(decimal(&json!(null)).is_none());
        assert!(decimal(&json!("n/a")).is_none());
        assert_eq!(money_text("5.5"), "5.50");
        assert_eq!(money_text("5"), "5.00");
        assert_eq!(money_text("5.595"), "5.595");
    }

    #[test]
    fn sums_are_exact() {
        let total: i128 = ["0.1", "0.2", "5.59", "-1.00"]
            .iter()
            .map(|d| micros(d).unwrap())
            .sum();
        assert_eq!(from_micros(total), "4.89");
        assert_eq!(from_micros(0), "0.00");
        assert_eq!(from_micros(-1_500_000), "-1.50");
        assert!(micros("1.0000001").is_none());
    }

    #[test]
    fn commission_ranges_read_as_people_write_them() {
        assert_eq!(
            commission_range(&json!([{"min": 5, "max": 5, "type": "percentage"}]), "USD"),
            json!(["5%"])
        );
        assert_eq!(
            commission_range(
                &json!([{"min": 3, "max": 8.5, "type": "percentage"}, {"min": 1, "max": 1, "type": "amount"}]),
                "USD"
            ),
            json!(["3-8.5%", "1 USD"])
        );
        assert_eq!(commission_range(&json!([]), "USD"), Value::Null);
    }

    #[test]
    fn a_feed_with_an_error_last_line_is_incomplete() {
        let body = concat!(
            "{\"meta\":{\"advertiser_name\":\"Example\"},\"product_basic\":{\"id\":\"1\",\"title\":\"A\"}}\n",
            "not json\n",
            "{\"error\":500,\"message\":\"Internal server error\"}\n"
        );
        let f = parse_feed(body);
        assert_eq!(f.products.len(), 1);
        assert_eq!(f.products[0]["title"], "A");
        assert_eq!(f.unreadable_lines, 1);
        assert_eq!(f.incomplete.as_deref(), Some("Internal server error"));
        let whole = parse_feed("{\"product_basic\":{\"id\":\"1\"}}\n");
        assert!(whole.incomplete.is_none());
    }

    #[test]
    fn a_link_answer_without_a_url_is_an_error() {
        let (url, short) = parse_link(&json!({
            "url": "https://www.awin1.com/cread.php?awinmid=1&awinaffid=2",
            "shortUrl": "https://tidd.ly/example"
        }))
        .unwrap();
        assert!(url.starts_with("https://www.awin1.com/"));
        assert_eq!(short.as_deref(), Some("https://tidd.ly/example"));
        let e = parse_link(&json!({"description": "Unknown error! Please try again later!"}))
            .unwrap_err();
        assert_eq!(e.exit_code(), 5);
        assert!(e.message().contains("Unknown error"));
    }

    #[test]
    fn the_quota_reads_a_string_limit() {
        let q = parse_quota(
            &json!({"shorten": {"publisherId": 1000001, "limit": "100", "usage": 7}}),
            1_000_001,
        )
        .unwrap();
        assert_eq!(q["limit"], 100);
        assert_eq!(q["used"], 7);
        assert_eq!(q["remaining"], 93);
        assert_eq!(parse_quota(&json!({}), 1).unwrap_err().exit_code(), 5);
    }
}
