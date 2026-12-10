//! `awin offers` (Awin's promotions and voucher codes) and `awin feeds
//! <ID>` (the products in an advertiser's Enhanced feed).

use pk_cli_core::{output, CliError, Paged};
use serde_json::Value;

use super::{one_line, Ctx};
use crate::awin;
use crate::cli::{FeedsArgs, OfferStatus, OfferType, OffersArgs};
use crate::config::{check_region, parse_id};

/// Offers per page: Awin's largest.
const PAGE_SIZE: u32 = 200;

/// Offers listed when `--limit` is not given.
const DEFAULT_OFFERS: usize = 200;

pub fn run(ctx: &Ctx, a: &OffersArgs) -> Result<(), CliError> {
    let advertisers = a
        .advertisers
        .iter()
        .map(|s| parse_id(s, "--advertiser"))
        .collect::<Result<Vec<_>, _>>()?;
    let region = a.region.as_deref().map(check_region).transpose()?;
    let limit = a.limit.unwrap_or(DEFAULT_OFFERS);
    if limit == 0 {
        return Err(CliError::Usage("--limit must be at least 1".into()));
    }
    let cfg = ctx.config()?;
    let publisher = ctx.publisher_id(&cfg)?;
    let transport = ctx.transport()?;
    let client = ctx.client(&transport)?;
    let membership = if a.all_programmes { "all" } else { "joined" };
    let status = match a.status {
        OfferStatus::Active => "active",
        OfferStatus::ExpiringSoon => "expiringSoon",
        OfferStatus::Upcoming => "upcoming",
    };
    let kind = match a.offer_type {
        OfferType::All => "all",
        OfferType::Promotion => "promotion",
        OfferType::Voucher => "voucher",
    };
    let mut rows: Vec<Value> = Vec::new();
    let mut total = None;
    let mut page = 1;
    loop {
        let body = awin::offers_body(
            &advertisers,
            membership,
            status,
            kind,
            region.as_deref(),
            page,
            PAGE_SIZE,
        );
        let (items, t) = awin::offers_page(&client, publisher, &body)?;
        total = t.or(total);
        let got = items.len();
        rows.extend(items);
        let done = got < PAGE_SIZE as usize
            || rows.len() >= limit
            || total.is_some_and(|t| rows.len() as u64 >= t);
        if done {
            break;
        }
        page += 1;
    }
    rows.truncate(limit);
    let mut list = Paged::new("offer", rows);
    list.total = total;
    if let Some(t) = total.filter(|t| *t > list.items.len() as u64) {
        let shown = list.items.len();
        list.warn(
            "more-available",
            format!("{shown} of {t} offers shown; raise --limit for more"),
        );
    }
    if ctx.json() {
        list.emit(true);
    } else {
        let view: Vec<Value> = list
            .items
            .iter()
            .map(|r| {
                let mut r = r.clone();
                for k in ["title", "advertiser"] {
                    if let Some(s) = r[k].as_str() {
                        r[k] = one_line(s, 40).into();
                    }
                }
                r
            })
            .collect();
        output::table(&output::table_view(
            &view,
            &[
                "offer_id",
                "type",
                "advertiser",
                "title",
                "code",
                "ends",
                "regions",
            ],
        ));
        for w in &list.warnings {
            eprintln!("warning: {}", w.message);
        }
    }
    Ok(())
}

pub fn feeds(ctx: &Ctx, a: &FeedsArgs) -> Result<(), CliError> {
    let advertiser = parse_id(&a.advertiser_id, "the advertiser id")?;
    let locale = check_locale(&a.locale)?;
    let cfg = ctx.config()?;
    let publisher = ctx.publisher_id(&cfg)?;
    let transport = ctx.transport()?;
    let client = ctx.client(&transport)?;
    let read = awin::feed(&client, publisher, advertiser, &locale)?;
    let mut rows = read.products;
    if let Some(needle) = &a.search {
        let needle = needle.to_lowercase();
        rows.retain(|r| {
            r["title"]
                .as_str()
                .is_some_and(|t| t.to_lowercase().contains(&needle))
        });
    }
    let total = rows.len();
    if let Some(n) = a.limit {
        rows.truncate(n);
    }
    let mut list = Paged::new("product", rows);
    list.total = Some(total as u64);
    if let Some(why) = &read.incomplete {
        list.warn(
            "incomplete-feed",
            format!("Awin stopped the feed early ({why}); the list is short"),
        );
    }
    if read.unreadable_lines > 0 {
        list.warn(
            "unreadable-lines",
            format!(
                "{} lines of the feed were not JSON and were skipped",
                read.unreadable_lines
            ),
        );
    }
    if ctx.json() {
        list.emit(true);
    } else {
        let view: Vec<Value> = list
            .items
            .iter()
            .map(|r| {
                let mut r = r.clone();
                if let Some(s) = r["title"].as_str() {
                    r["title"] = one_line(s, 50).into();
                }
                r
            })
            .collect();
        output::table(&output::table_view(
            &view,
            &["id", "title", "price", "availability", "tracking_link"],
        ));
        for w in &list.warnings {
            eprintln!("warning: {}", w.message);
        }
    }
    Ok(())
}

/// A feed locale as Awin writes it: `en_US`.
pub fn check_locale(locale: &str) -> Result<String, CliError> {
    let ok = matches!(locale.split_once('_'), Some((l, c))
        if l.len() == 2 && c.len() == 2
            && l.chars().all(|x| x.is_ascii_lowercase())
            && c.chars().all(|x| x.is_ascii_uppercase()));
    if ok {
        Ok(locale.to_string())
    } else {
        Err(CliError::Usage(format!(
            "--locale `{locale}` is not a feed locale such as en_US or en_GB"
        )))
    }
}
