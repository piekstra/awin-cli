//! Contract tests over the fixtures: each one goes through the same parser
//! the command uses, and the fields its table and JSON read are asserted,
//! so a renamed field at Awin fails here instead of emptying a column.

mod support;

use awin::awin as api;
use serde_json::Value;
use support::fixture;

fn json(name: &str) -> Value {
    serde_json::from_str(&fixture(name)).unwrap()
}

#[test]
fn accounts() {
    let a = api::parse_accounts(&json("accounts.json")).unwrap();
    assert_eq!(a.len(), 2);
    assert_eq!(a[0].account_id, 1_000_001);
    assert!(a[0].is_publisher());
    assert!(!a[1].is_publisher());
    assert_eq!(a[0].name, "Example Publisher");
    assert_eq!(a[0].user_role, "userAdmin");
    assert!(api::parse_accounts(&serde_json::json!([])).is_err());
}

#[test]
fn programmes() {
    let list = json("programmes-joined.json");
    let row = api::programme_row(&list[0], Some("joined"));
    for k in [
        "advertiser_id",
        "name",
        "status",
        "region",
        "currency",
        "sector",
    ] {
        assert!(row.get(k).is_some(), "{k} missing from {row}");
    }
}

#[test]
fn programme_details() {
    let d = api::parse_programme_details(&json("programme-details.json"), 2_000_001).unwrap();
    for k in [
        "advertiser_id",
        "name",
        "membership",
        "commission",
        "region",
        "currency",
        "deeplink_enabled",
        "domains",
        "tracking",
        "kpi",
        "profile_url",
    ] {
        assert!(d.get(k).is_some(), "{k} missing from {d}");
    }
    assert_eq!(d["kpi"]["epc"], 0.11);
    assert!(api::parse_programme_details(&serde_json::json!({}), 1).is_err());
}

#[test]
fn commission_groups() {
    let g = api::parse_commission_groups(&json("commission-groups.json")).unwrap();
    assert_eq!(g[0]["rate"], "5%");
    assert_eq!(g[0]["percentage"], 5);
    assert_eq!(g[1]["rate"], "1.00 USD");
    assert_eq!(g[1]["amount"]["amount"], "1.00");
}

#[test]
fn transactions() {
    let list = json("transactions-february.json");
    let t = api::transaction_row(&list[0]);
    assert_eq!(t["id"], 4_000_000_002u64);
    assert_eq!(t["date"], "2026-02-15T08:00:00");
    assert_eq!(t["status"], "pending");
    assert_eq!(t["sale"]["amount"], "110.00");
    assert_eq!(t["commission"]["amount"], "5.50");
    assert_eq!(t["commission"]["currency"], "USD");
    assert_eq!(t["clickref"], "instagram-post-2");
    assert!(t.get("validation_date").is_none(), "null is omitted");
    let declined = api::transaction_row(&list[1]);
    assert_eq!(declined["decline_reason"], "Order returned");
    assert!(declined.get("clickref").is_none());
}

#[test]
fn report() {
    let rows = json("report-advertiser.json");
    let r = api::report_row(&rows[0]);
    for k in [
        "advertiser_id",
        "advertiser",
        "clicks",
        "sales",
        "sale_value",
        "commission",
        "pending_commission",
        "confirmed_commission",
        "declined_commission",
    ] {
        assert!(r.get(k).is_some(), "{k} missing from {r}");
    }
    assert_eq!(r["sale_value"]["amount"], "355.00");
    assert_eq!(r["commission"]["amount"], "17.75");
    let empty = api::report_row(&rows[1]);
    assert_eq!(empty["commission"]["amount"], "0.00");
}

#[test]
fn link_and_quota() {
    let (url, short) = api::parse_link(&json("link.json")).unwrap();
    assert!(url.contains("awinmid=2000001"));
    assert!(short.is_none());
    let (_, short) = api::parse_link(&json("link-shortened.json")).unwrap();
    assert_eq!(short.as_deref(), Some("https://tidd.ly/synthetic1"));
    assert_eq!(
        api::parse_link(&json("link-refused.json"))
            .unwrap_err()
            .exit_code(),
        5
    );
    let q = api::parse_quota(&json("link-quota.json"), 1_000_001).unwrap();
    assert_eq!(q["limit"], 100);
}

#[test]
fn offers() {
    let (rows, total) = api::parse_offers(&json("offers-page-1.json")).unwrap();
    assert_eq!(total, Some(2));
    for k in [
        "offer_id",
        "type",
        "advertiser",
        "title",
        "code",
        "ends",
        "regions",
    ] {
        assert!(rows[0].get(k).is_some(), "{k} missing from {}", rows[0]);
    }
    assert!(rows[1].get("code").is_none(), "a promotion has no code");
}

#[test]
fn feeds() {
    let f = api::parse_feed(&fixture("feed-en_US.jsonl"));
    assert_eq!(f.products.len(), 2);
    assert!(f.incomplete.is_none());
    for k in [
        "id",
        "title",
        "price",
        "availability",
        "tracking_link",
        "advertiser",
    ] {
        assert!(
            f.products[0].get(k).is_some(),
            "{k} missing from {}",
            f.products[0]
        );
    }
    let cut = api::parse_feed(&fixture("feed-en_GB-incomplete.jsonl"));
    assert_eq!(cut.products.len(), 1);
    assert!(cut.incomplete.is_some());
}
