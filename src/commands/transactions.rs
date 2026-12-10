//! `awin transactions --since --until`: Awin's transaction list, fetched in
//! windows of at most 31 days (Awin's limit per call), newest first.

use std::collections::BTreeMap;

use pk_cli_core::{output, CliError};
use serde_json::{json, Value};

use super::Ctx;
use crate::awin::{self, TxQuery};
use crate::cli::TransactionsArgs;
use crate::config::{check_timezone, parse_id};
use crate::range::{DateRange, MAX_WINDOW_DAYS};

/// `--since` defaults to this many days before `--until`.
pub const DEFAULT_DAYS: i64 = 30;

/// Awin's documented limit for its legacy API, per user.
pub const CALLS_PER_MINUTE: usize = 20;

/// The gap between calls when a range needs more than a minute's worth.
const PACE: std::time::Duration = std::time::Duration::from_secs(3);

pub fn run(ctx: &Ctx, a: &TransactionsArgs) -> Result<(), CliError> {
    let range = DateRange::from_flags(a.since.as_deref(), a.until.as_deref(), DEFAULT_DAYS)?;
    let advertiser = a
        .advertiser
        .as_deref()
        .map(|s| parse_id(s, "--advertiser"))
        .transpose()?;
    let tz = a.timezone.as_deref().map(check_timezone).transpose()?;
    let cfg = ctx.config()?;
    let publisher = ctx.publisher_id(&cfg)?;
    let query = TxQuery {
        timezone: tz.unwrap_or_else(|| cfg.timezone().to_string()),
        date_type: a.date_type.as_awin().into(),
        status: a.status.map(|s| s.as_awin().to_string()),
        advertiser,
    };
    let transport = ctx.transport()?;
    let client = ctx.client(&transport)?;
    let windows = range.windows(MAX_WINDOW_DAYS);
    if windows.len() > 1 {
        ctx.note(format!(
            "{} to {}: {} calls of at most {MAX_WINDOW_DAYS} days",
            range.since_iso(),
            range.until_iso(),
            windows.len()
        ));
    }
    // Awin allows 20 calls a minute per user: a range of more windows than
    // that is spaced out rather than run into a 429.
    let pace = windows.len() >= CALLS_PER_MINUTE;
    if pace {
        ctx.note(format!(
            "spacing the calls {}s apart for Awin's limit of {CALLS_PER_MINUTE} a minute",
            PACE.as_secs()
        ));
    }
    let mut rows = Vec::new();
    for (i, w) in windows.iter().enumerate() {
        if pace && i > 0 {
            std::thread::sleep(PACE);
        }
        rows.extend(awin::transactions(&client, publisher, w, &query)?);
    }
    // Newest first; a transaction on a window's edge is in one window only,
    // but drop a repeat by id all the same.
    rows.sort_by(|a, b| {
        b["date"]
            .as_str()
            .unwrap_or("")
            .cmp(a["date"].as_str().unwrap_or(""))
    });
    let mut seen = std::collections::HashSet::new();
    rows.retain(|r| seen.insert(r["id"].to_string()));
    let total = rows.len();
    let totals = totals(&rows);
    if let Some(n) = a.limit {
        rows.truncate(n);
    }
    let payload = json!({
        "since": range.since_iso(),
        "until": range.until_iso(),
        "timezone": query.timezone,
        "date_type": query.date_type,
        "calls": windows.len(),
        "items": rows,
        "total": total,
        "totals": totals,
    });
    output::emit(ctx.json(), "transaction-list", payload, |v| {
        let items = output::rows_of(v, "items");
        let view: Vec<Value> = items
            .iter()
            .map(|r| {
                json!({
                    "date": r["date"].as_str().map(|d| d.replace('T', " ")),
                    "id": r["id"],
                    "advertiser_id": r["advertiser_id"],
                    "status": r["status"],
                    "sale": r["sale"],
                    "commission": r["commission"],
                    "clickref": r["clickref"],
                })
            })
            .collect();
        output::table(&output::table_view(
            &view,
            &[
                "date",
                "id",
                "advertiser_id",
                "status",
                "sale",
                "commission",
                "clickref",
            ],
        ));
        if items.len() < total {
            eprintln!("{} of {total} shown", items.len());
        }
        for t in v["totals"].as_array().into_iter().flatten() {
            let count = t["count"].as_u64().unwrap_or(0);
            eprintln!(
                "{} {}: {count} transaction{}, sales {}, commission {}",
                t["status"].as_str().unwrap_or(""),
                t["currency"].as_str().unwrap_or(""),
                if count == 1 { "" } else { "s" },
                t["sales"].as_str().unwrap_or(""),
                t["commission"].as_str().unwrap_or("")
            );
        }
    });
    Ok(())
}

/// Count, sales and commission per status and currency, summed exactly.
pub fn totals(rows: &[Value]) -> Vec<Value> {
    let mut by: BTreeMap<(String, String), (u64, i128, i128)> = BTreeMap::new();
    for r in rows {
        let status = r["status"].as_str().unwrap_or("unknown").to_string();
        let currency = r["commission"]["currency"]
            .as_str()
            .or(r["sale"]["currency"].as_str())
            .unwrap_or("")
            .to_string();
        let e = by.entry((status, currency)).or_default();
        e.0 += 1;
        e.1 += r["sale"]["amount"]
            .as_str()
            .and_then(awin::micros)
            .unwrap_or(0);
        e.2 += r["commission"]["amount"]
            .as_str()
            .and_then(awin::micros)
            .unwrap_or(0);
    }
    by.into_iter()
        .map(|((status, currency), (count, sales, comm))| {
            json!({
                "status": status,
                "currency": currency,
                "count": count,
                "sales": awin::from_micros(sales),
                "commission": awin::from_micros(comm),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn totals_group_by_status_and_currency() {
        let row = |status: &str, sale: &str, comm: &str| {
            json!({
                "status": status,
                "sale": {"amount": sale, "currency": "USD"},
                "commission": {"amount": comm, "currency": "USD"},
            })
        };
        let t = totals(&[
            row("pending", "100.00", "5.00"),
            row("pending", "0.10", "0.20"),
            row("approved", "50.00", "2.50"),
        ]);
        assert_eq!(
            t,
            vec![
                json!({"status": "approved", "currency": "USD", "count": 1, "sales": "50.00", "commission": "2.50"}),
                json!({"status": "pending", "currency": "USD", "count": 2, "sales": "100.10", "commission": "5.20"}),
            ]
        );
    }
}
