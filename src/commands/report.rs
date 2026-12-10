//! `awin report --since --until`: Awin's advertiser performance report,
//! clicks, sales and commission per advertiser.

use std::collections::BTreeMap;

use pk_cli_core::{output, CliError};
use serde_json::{json, Value};

use super::{one_line, Ctx};
use crate::awin::{self, ReportQuery};
use crate::cli::ReportArgs;
use crate::config::{check_region, check_timezone};
use crate::range::DateRange;

/// `--since` defaults to this many days before `--until`.
pub const DEFAULT_DAYS: i64 = 30;

pub fn run(ctx: &Ctx, a: &ReportArgs) -> Result<(), CliError> {
    let range = DateRange::from_flags(a.since.as_deref(), a.until.as_deref(), DEFAULT_DAYS)?;
    let region = a.region.as_deref().map(check_region).transpose()?;
    let tz = a.timezone.as_deref().map(check_timezone).transpose()?;
    let cfg = ctx.config()?;
    let publisher = ctx.publisher_id(&cfg)?;
    let query = ReportQuery {
        region: region.unwrap_or_else(|| cfg.region().to_string()),
        timezone: tz.unwrap_or_else(|| cfg.timezone().to_string()),
        date_type: a.date_type.as_awin().into(),
    };
    let transport = ctx.transport()?;
    let client = ctx.client(&transport)?;
    let mut rows = awin::advertiser_report(&client, publisher, &range, &query)?;
    rows.sort_by(|a, b| {
        let c = |r: &Value| r["clicks"].as_u64().unwrap_or(0);
        c(b).cmp(&c(a))
    });
    let totals = totals(&rows);
    let payload = json!({
        "since": range.since_iso(),
        "until": range.until_iso(),
        "region": query.region,
        "timezone": query.timezone,
        "date_type": query.date_type,
        "items": rows,
        "totals": totals,
    });
    output::emit(ctx.json(), "advertiser-report", payload, |v| {
        let view: Vec<Value> = output::rows_of(v, "items")
            .iter()
            .map(|r| {
                let mut r = r.clone();
                if let Some(n) = r["advertiser"].as_str() {
                    r["advertiser"] = one_line(n, 30).into();
                }
                r
            })
            .collect();
        output::table(&output::table_view(
            &view,
            &[
                "advertiser_id",
                "advertiser",
                "clicks",
                "sales",
                "sale_value",
                "commission",
                "pending_commission",
                "confirmed_commission",
            ],
        ));
        for t in v["totals"].as_array().into_iter().flatten() {
            eprintln!(
                "total {}: {} clicks, {} sales, sales {}, commission {} ({} pending, {} confirmed)",
                t["currency"].as_str().unwrap_or(""),
                t["clicks"],
                t["sales"],
                t["sale_value"].as_str().unwrap_or(""),
                t["commission"].as_str().unwrap_or(""),
                t["pending_commission"].as_str().unwrap_or(""),
                t["confirmed_commission"].as_str().unwrap_or("")
            );
        }
    });
    Ok(())
}

/// Clicks, sales and commission summed per currency, exactly.
pub fn totals(rows: &[Value]) -> Vec<Value> {
    #[derive(Default)]
    struct Sum {
        clicks: u64,
        sales: u64,
        value: i128,
        comm: i128,
        pending: i128,
        confirmed: i128,
    }
    let money = |r: &Value, k: &str| -> i128 {
        r[k]["amount"].as_str().and_then(awin::micros).unwrap_or(0)
    };
    let mut by: BTreeMap<String, Sum> = BTreeMap::new();
    for r in rows {
        let cur = r["currency"].as_str().unwrap_or("").to_string();
        let s = by.entry(cur).or_default();
        s.clicks += r["clicks"].as_u64().unwrap_or(0);
        s.sales += r["sales"].as_u64().unwrap_or(0);
        s.value += money(r, "sale_value");
        s.comm += money(r, "commission");
        s.pending += money(r, "pending_commission");
        s.confirmed += money(r, "confirmed_commission");
    }
    by.into_iter()
        .map(|(currency, s)| {
            json!({
                "currency": currency,
                "clicks": s.clicks,
                "sales": s.sales,
                "sale_value": awin::from_micros(s.value),
                "commission": awin::from_micros(s.comm),
                "pending_commission": awin::from_micros(s.pending),
                "confirmed_commission": awin::from_micros(s.confirmed),
            })
        })
        .collect()
}
